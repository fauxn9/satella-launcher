//! A script of the title's that asks for a field of no object goes on (`LARP_SCRIPT_GUARD`).
//!
//! What runs the title's scripts (title+0x3de2550) reads and writes a field at its object's address, the field's offset and 8, and never asks whether there
//! is an object. A script without one where it counts on one ends the title (`0xc0000005`, an address near 0), most often in a mission and at the same place
//! each time. Here such a read gives 0 and such a write goes nowhere, and the script goes on with "no", "none" or 0. So does a load through an address a
//! script made itself of no object, as a clean-up does that asks whether two handles are 0.
//!
//! A call on no object stays the title's end, but for one that is known: a script of a parachute's calls something that is not there, and has a way for "no"
//! right behind the call.
//!
//! Only what would have ended the title comes this way: Windows asks at a fault ([`super::known_faults`] has the handler), and nothing is done before one.
//!
//! On by default; `LARP_SCRIPT_GUARD=0` (or `off`) has such a script end the title. From Tequila 1.1.0 (`script_guard.rs`, `parachute_guard.rs`, recompdev),
//! the load also as VODKA 0.9.1 (skuza) answers it, all GPL-3.0-or-later.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

use super::code::Code;
use super::known_faults::{listen, number, stands};
use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};

/// What runs the scripts, from its first instruction to behind its last, and one of its reads of a field, by which it is known.
const RUNS: std::ops::Range<usize> = 0x3de_2550..0x3de_9bab;
const A_FIELD: (usize, Code) = (0x3de_8e27, Code::new(5, 0x68cd_5e2d_36e5_11ad));
/// The load through an address of a script's own, `mov edx, [rdx]`, with what leads to it and the jump behind it.
const THROUGH: (usize, Code) = (0x3de_5028, Code::new(15, 0xbf0c_b224_f028_9984));
const THROUGH_AT: usize = THROUGH.0 + 8;
/// The call on an object, where it reads what the object is, and where it goes on after a call.
const CALL: (usize, Code) = (0x3de_5cea, Code::new(9, 0x2f88_de7d_1d8c_0d16));
const CALLED: (usize, Code) = (0x3de_5e47, Code::new(12, 0xe244_8a82_8991_b01b));

/// What an object is stands in its first 8 bytes; its fields come behind them.
const FIRST: usize = 8;
/// Nothing is ever mapped below: an address there is a field of no object.
const NOTHING: usize = 0x1_0000;

static BASE: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicU64 = AtomicU64::new(0);
/// Of the last: the script's number, and the field.
static SCRIPT: AtomicU32 = AtomicU32::new(0);
static FIELD: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    /// Into a register, all of it.
    Load(usize),
    LoadVector(usize),
    /// Written, or changed in place.
    Store,
}

/// The access to a field, `[object + offset + 8]`, at the beginning of `code`: what it is, the address's two registers in either order, and its length.
/// `None` for any other instruction than those the title has for it.
fn field(code: &[u8]) -> Option<(Access, [usize; 2], usize)> {
    let at = |i: usize| code.get(i).copied();
    // `vmovaps`, both ways, with the two-byte prefix.
    if at(0)? == 0xc5 {
        let (vex, opcode) = (at(1)?, at(2)?);
        let (register, address) = operand(at(3)?, at(4)?, at(5)?, if vex & 0x80 == 0 { 4 } else { 0 })?;
        return match (vex & 0x7f, opcode) {
            (0x78, 0x28) => Some((Access::LoadVector(register), address, 6)),
            (0x78, 0x29) => Some((Access::Store, address, 6)),
            _ => None,
        };
    }
    let half = at(0)? == 0x66;
    let mut i = usize::from(half);
    let rex = if at(i)? & 0xf0 == 0x40 { at(i)? & 0x0f } else { 0 };
    i += usize::from(at(i)? & 0xf0 == 0x40);
    let opcode = at(i)?;
    i += 1;
    let load = match opcode {
        // Of 4 or 8 bytes: the register's upper half is 0 too.
        0x8b if !half => true,
        0x88 | 0x89 => false,
        // Of 1 or 2 bytes, with zeros or the sign above them.
        0x0f if !half && matches!(at(i)?, 0xb6 | 0xb7 | 0xbe | 0xbf) => {
            i += 1;
            true
        }
        // One more or one less, in place.
        0xff if !half && (at(i)? >> 3) & 7 <= 1 => false,
        _ => return None,
    };
    let (register, address) = operand(at(i)?, at(i + 1)?, at(i + 2)?, rex)?;
    Some((if load { Access::Load(register) } else { Access::Store }, address, i + 3))
}

/// The register and the two of the address: `[a + b + 8]` alone.
fn operand(modrm: u8, sib: u8, displacement: u8, rex: u8) -> Option<(usize, [usize; 2])> {
    if modrm & 0xc7 != 0x44 || sib >> 6 != 0 || usize::from(displacement) != FIRST {
        return None;
    }
    let register = |low: u8, high: u8| usize::from(low & 7 | u8::from(rex & high != 0) << 3);
    let index = register(sib >> 3, 2);
    // (4 is no index.)
    (index != 4).then(|| (register(modrm >> 3, 4), [register(sib, 1), index]))
}

fn register(ctx: &mut CONTEXT, number: usize) -> &mut u64 {
    match number {
        0 => &mut ctx.Rax,
        1 => &mut ctx.Rcx,
        2 => &mut ctx.Rdx,
        3 => &mut ctx.Rbx,
        4 => &mut ctx.Rsp,
        5 => &mut ctx.Rbp,
        6 => &mut ctx.Rsi,
        7 => &mut ctx.Rdi,
        8 => &mut ctx.R8,
        9 => &mut ctx.R9,
        10 => &mut ctx.R10,
        11 => &mut ctx.R11,
        12 => &mut ctx.R12,
        13 => &mut ctx.R13,
        14 => &mut ctx.R14,
        _ => &mut ctx.R15,
    }
}

/// Puts it on for the title at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    if blake3_hex != super::BUILD {
        return;
    }
    if !super::switch::on_by_default("LARP_SCRIPT_GUARD") {
        tracing::info!("script guard: a script that asks for a field of no object ends the title (LARP_SCRIPT_GUARD=0)");
        return;
    }
    if !stands(base + A_FIELD.0, &A_FIELD.1) || !listen() {
        tracing::warn!("script guard: other code, or Windows takes no handler: a script that asks for a field of no object ends the title");
        return;
    }
    BASE.store(base, Relaxed);
    tracing::info!("hook: a script that asks for a field of no object gets 0 and goes on (LARP_SCRIPT_GUARD)");
}

/// For the exception handler: whether `ctx` now goes on past the fault. If not, nothing was changed.
pub(super) fn recover(fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let base = BASE.load(Relaxed);
    if base == 0 || fault.ExceptionCode != EXCEPTION_ACCESS_VIOLATION || fault.NumberParameters < 2 || !RUNS.contains(&(ctx.Rip as usize).wrapping_sub(base)) {
        return false;
    }
    let script = number(ctx.Rsp.wrapping_add(0x50)).map(u64::from_le_bytes).and_then(|script| number(script.wrapping_add(0x10))).map_or(0, u32::from_le_bytes);
    let asked = fault.ExceptionInformation[1];
    if !past_a_field(base, fault, ctx) && !past_a_call(base, script, fault, ctx, stands) {
        return false;
    }
    COUNT.fetch_add(1, Relaxed);
    SCRIPT.store(script, Relaxed);
    FIELD.store(asked.saturating_sub(FIRST) as u32, Relaxed);
    true
}

/// A field of no object: 0 if it is read, nowhere if it is written.
fn past_a_field(base: usize, fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let asked = fault.ExceptionInformation[1];
    if !(FIRST..NOTHING).contains(&asked) {
        return false;
    }
    if ctx.Rip as usize == base + THROUGH_AT {
        // (The whole address is the field's: the object's, 0, is in it.)
        if ctx.Rdx as usize != asked || !stands(base + THROUGH.0, &THROUGH.1) {
            return false;
        }
        ctx.Rdx = 0;
        ctx.Rip += 2;
        return true;
    }
    let Some((access, [a, b], length)) = number::<8>(ctx.Rip).and_then(|code| field(&code)) else { return false };
    if *register(ctx, a) != 0 && *register(ctx, b) != 0 {
        return false;
    }
    match access {
        Access::Load(into) => *register(ctx, into) = 0,
        // SAFETY: the registers saved with every fault; a number is below 16.
        Access::LoadVector(into) => unsafe { ctx.Anonymous.FltSave.XmmRegisters[into] = std::mem::zeroed() },
        Access::Store => {}
    }
    ctx.Rip += length as u64;
    true
}

/// The script with the call that may fail, where it goes on and by which eight bytes, and what it gives: no object, and these two.
const PARACHUTE: u32 = 0x3f82_5ed2;
const NEXT: (u64, Code) = (0x1_d31e, Code::new(8, 0xe4a1_c239_2652_e336));
const GIVEN: [u64; 3] = [0, 0x8639_39b8, 1];
/// What is called, by what the title has in two registers for it.
const METHOD: (u64, u64) = (0x82a6, 40);

/// The one call on no object whose script has a way for "no" right behind it: the three things given are taken from the script's stack but for the first,
/// which is 0 and the answer.
fn past_a_call(base: usize, script: u32, fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT, stands: impl Fn(usize, &Code) -> bool) -> bool {
    let word = |at: u64| number(at).map(u64::from_le_bytes);
    let matches = || {
        let (program, machine) = (word(ctx.Rsp + 0x50)?, word(ctx.Rsp + 0x58)?);
        let next = word(program + 0xe8)? + NEXT.0;
        let first = word(ctx.R13)?.checked_sub(8 * GIVEN.len() as u64)?;
        let is = machine + 0x90 == ctx.R13
            && next == ctx.Rsi
            && word(word(machine + 0x48)?)? == next
            && stands(next as usize, &NEXT.1)
            && (0..).zip(GIVEN).all(|(i, given)| word(first + 8 * i) == Some(given));
        is.then_some((machine, first + 8))
    };
    if script != PARACHUTE
        || ctx.Rip as usize != base + CALL.0
        || fault.ExceptionInformation[..2] != [0, 0]
        || (ctx.R15, ctx.R14, ctx.Rbx, ctx.Rbp) != (0, GIVEN.len() as u64, METHOD.0, METHOD.1)
        || ![CALL, CALLED].iter().all(|(at, code)| stands(base + at, code))
    {
        return false;
    }
    let Some((machine, top)) = matches() else { return false };
    // SAFETY: the top of this thread's script's own stack, read through this address just now; the title writes it after every call.
    unsafe { (ctx.R13 as *mut u64).write(top) };
    (ctx.Rbp, ctx.Rdi) = (machine, 8 * GIVEN.len() as u64);
    ctx.Rip = (base + CALLED.0) as u64;
    true
}

/// What there is to say since the last time: each of the first eight, then each doubling. For the one thread that asks now and then.
pub(super) fn notice() -> Option<String> {
    static SAID: AtomicU64 = AtomicU64::new(0);
    let (said, n) = (SAID.load(Relaxed), COUNT.load(Relaxed));
    if n == said || (said >= 8 && n < 2 * said) {
        return None;
    }
    SAID.store(n, Relaxed);
    let (script, field) = (SCRIPT.load(Relaxed), FIELD.load(Relaxed));
    Some(format!("script guard: a script asked for a field of no object and went on with 0: {n} times, the last {script:#010x} for {field:#x} (LARP_SCRIPT_GUARD)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every form a field's access has, and what each is.
    const FORMS: &[(&[u8], Access, [usize; 2])] = &[
        (&[0x0f, 0xb6, 0x4c, 0x11, 0x08], Access::Load(1), [1, 2]),
        (&[0x0f, 0xbf, 0x4c, 0x11, 0x08], Access::Load(1), [1, 2]),
        (&[0x8b, 0x44, 0x10, 0x08], Access::Load(0), [0, 2]),
        (&[0x48, 0x8b, 0x54, 0x01, 0x08], Access::Load(2), [1, 0]),
        (&[0x4f, 0x8b, 0x74, 0x3c, 0x08], Access::Load(14), [12, 15]),
        (&[0x4c, 0x8b, 0x44, 0x01, 0x08], Access::Load(8), [1, 0]),
        (&[0x49, 0x8b, 0x54, 0x08, 0x08], Access::Load(2), [8, 1]),
        (&[0x88, 0x4c, 0x10, 0x08], Access::Store, [0, 2]),
        (&[0x66, 0x42, 0x89, 0x4c, 0x02, 0x08], Access::Store, [2, 8]),
        (&[0x4d, 0x89, 0x44, 0x0f, 0x08], Access::Store, [15, 1]),
        (&[0xff, 0x4c, 0x11, 0x08], Access::Store, [1, 2]),
        (&[0xc5, 0xf8, 0x28, 0x44, 0x11, 0x08], Access::LoadVector(0), [1, 2]),
        (&[0xc5, 0xf8, 0x29, 0x44, 0x08, 0x08], Access::Store, [0, 1]),
    ];

    #[test]
    fn every_form_is_read_right_and_no_other_is_one() {
        for &(code, access, address) in FORMS {
            assert_eq!(field(&[code, &[0xe9, 0xf8]].concat()), Some((access, address, code.len())), "{code:02x?}");
        }
        // What an object is; a call and a jump through a table; no index; another distance; twice the offset; a half that leaves the rest of its register.
        let others: [&[u8]; 8] = [
            &[0x49, 0x8b, 0x3f, 0x48, 0x89, 0xf9],
            &[0xff, 0x50, 0x28, 0, 0, 0],
            &[0xff, 0x64, 0x11, 0x08, 0, 0],
            &[0x48, 0x8b, 0x44, 0x24, 0x08, 0],
            &[0x0f, 0xb7, 0x44, 0x10, 0x10, 0],
            &[0x8b, 0x44, 0x50, 0x08, 0, 0],
            &[0x66, 0x8b, 0x4c, 0x11, 0x08, 0],
            &[0x0f],
        ];
        assert!(others.iter().all(|code| field(code).is_none()));
    }

    /// A read that failed at `address`, and registers that are all 0.
    fn fault(address: usize) -> (EXCEPTION_RECORD, CONTEXT) {
        // SAFETY: numbers, pointers and arrays of bytes.
        let (mut fault, ctx): (EXCEPTION_RECORD, CONTEXT) = unsafe { std::mem::zeroed() };
        (fault.ExceptionCode, fault.NumberParameters, fault.ExceptionInformation[1]) = (EXCEPTION_ACCESS_VIOLATION, 2, address);
        (fault, ctx)
    }

    #[test]
    fn a_field_of_no_object_is_0_and_any_other_fault_stays_one() {
        for &(code, access, address) in FORMS {
            let code = [code, &[0x90; 8]].concat();
            let length = code.len() - 8;
            for none in 0..2 {
                let (at, mut ctx) = fault(0x11d);
                for number in 0..16 {
                    *register(&mut ctx, number) = 0x7000_0000 + number as u64;
                }
                ctx.Rip = code.as_ptr() as u64;
                assert!(!past_a_field(0, &at, &mut ctx), "both name something");
                *register(&mut ctx, address[none]) = 0;
                *register(&mut ctx, address[1 - none]) = 0x115;
                assert!([NOTHING, usize::MAX, 0, 7].iter().all(|&other| !past_a_field(0, &fault(other).0, &mut ctx)), "not a field of no object");
                assert!(past_a_field(0, &at, &mut ctx) && ctx.Rip == (code.as_ptr() as usize + length) as u64, "{code:02x?}");
                if let Access::Load(into) = access {
                    assert_eq!(*register(&mut ctx, into), 0);
                }
            }
        }
    }

    /// The parachute's script, where it calls what is not there: the two things given behind the object go from its stack, and nothing else is touched.
    #[test]
    fn the_one_call_known_is_answered_no() {
        let base = 0x1_8000_0000;
        let next = NEXT.0;
        for wrong in 0..6 {
            let mut stack = [123, GIVEN[0], GIVEN[1] + u64::from(wrong == 3), GIVEN[2]];
            let top = stack.as_mut_ptr().wrapping_add(4) as u64;
            let (mut program, mut machine, mut frame) = ([0u64; 30], [0u64; 19], [0u64; 12]);
            (machine[0x48 / 8], machine[0x90 / 8]) = (&raw const next as u64, top);
            (frame[0x50 / 8], frame[0x58 / 8]) = (program.as_mut_ptr() as u64, machine.as_mut_ptr() as u64);
            let (at, mut ctx) = fault(0);
            (ctx.Rip, ctx.Rsp) = ((base + CALL.0) as u64, frame.as_ptr() as u64);
            (ctx.R13, ctx.R14, ctx.Rsi) = (machine.as_mut_ptr().wrapping_add(0x90 / 8) as u64, 3, next);
            (ctx.Rbx, ctx.Rbp) = METHOD;
            match wrong {
                1 => ctx.R15 = 1,
                2 => ctx.Rsi += 1,
                4 => ctx.Rbp += 1,
                _ => {}
            }
            let script = if wrong == 5 { 7 } else { PARACHUTE };
            assert_eq!(past_a_call(base, script, &at, &mut ctx, |_, _| true), wrong == 0, "{wrong}");
            let left = if wrong == 0 { (top - 16, base + CALLED.0) } else { (top, base + CALL.0) };
            // SAFETY: the test's own, which the call may have written.
            assert_eq!((unsafe { (&raw const machine[0x90 / 8]).read_volatile() }, ctx.Rip as usize), left);
            if wrong == 0 {
                assert_eq!((ctx.Rbp, ctx.Rdi, ctx.Rsi), (machine.as_ptr() as u64, 24, next));
            }
        }
    }

    /// Outside what runs the scripts nothing is looked at, whatever the code there.
    #[test]
    fn only_what_runs_the_scripts_is_seen_to() {
        let (at, mut ctx) = fault(0x11d);
        ctx.Rip = 0x1_0000_0000;
        assert!(!recover(&at, &mut ctx));
    }
}
