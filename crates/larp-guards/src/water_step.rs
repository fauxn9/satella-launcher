//! Shallow water goes by the clock (`LARP_WATER_STEP`).
//!
//! Waves at a beach, and the rings round what stands in shallow water, are worked out by the card in steps, one for each picture, and each is a thirtieth of
//! a second whatever the picture took. That is right at 30 pictures a second and too fast at any other rate. Here a step is as long as the time since the
//! last one, and never longer than the title's.
//!
//! On by default; `LARP_WATER_STEP=0` (or `off`) leaves the title's code. From Tequila 1.1.0 (`water_step.rs`, recompdev), from LarpSandwich Native
//! (freshdyn0, `89a0481f`), all GPL-3.0-or-later.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use super::code::Code;
use super::place::{self, DetourError};

/// A step of the title's, in seconds.
const TITLES: f32 = 1.0 / 30.0;
/// The call that has all waters take their step, once for each picture; and for each water those of the two that are told how long it is: in xmm3, and at the
/// address in r9. Each with where it goes.
const CALLS: [(usize, Code, usize); 3] = [
    (0x262_66f3, Code::new(5, 0x4d75_5b98_80b3_9b1b), 0x2e7_86f0),
    (0xaa_2a63, Code::new(5, 0x9639_4725_feef_2d9a), 0x88_d4f0),
    (0xaa_2a9a, Code::new(5, 0x82df_46e8_e2d9_db00), 0xaa_2d40),
];

/// The step, as the two below pass it on.
static STEP: AtomicU32 = AtomicU32::new(TITLES.to_bits());
static ORIGINALS: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];

/// How long the step is that comes `gone` seconds after the last: what is more than the title's is forgotten, as it is there.
fn step(gone: f32) -> f32 {
    gone.clamp(0.001, TITLES)
}

extern "system" fn all(waters: usize, list: usize) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let now = Instant::now();
    let last = LAST.lock().unwrap_or_else(PoisonError::into_inner).replace(now);
    STEP.store(step(last.map_or(TITLES, |last| (now - last).as_secs_f32())).to_bits(), Relaxed);
    // SAFETY: the title's function with its own arguments, stored before this could be reached.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize, usize)>(ORIGINALS[0].load(Relaxed))(waters, list) }
}

#[unsafe(naked)]
extern "system" fn begins() {
    core::arch::naked_asm!("vmovss xmm3, dword ptr [rip + {step}]", "jmp qword ptr [rip + {next} + 8]", step = sym STEP, next = sym ORIGINALS)
}

#[unsafe(naked)]
extern "system" fn goes() {
    core::arch::naked_asm!("mov eax, dword ptr [rip + {step}]", "mov dword ptr [r9], eax", "jmp qword ptr [rip + {next} + 16]", step = sym STEP, next = sym ORIGINALS)
}

unsafe fn place(base: usize) -> Result<(), DetourError> {
    let ours = [all as *const () as usize, begins as *const () as usize, goes as *const () as usize];
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet. All are compared before one is changed; the title's own step stands
    // until the first call has made one.
    unsafe {
        let mut were = [[0u8; 5]; 3];
        for (was, (at, code, _)) in were.iter_mut().zip(CALLS) {
            *was = code.read(base + at).ok_or(DetourError::OtherCode(base + at))?.try_into().expect("a call is five bytes");
        }
        for (i, (at, _, to)) in CALLS.into_iter().enumerate() {
            ORIGINALS[i].store(base + to, Relaxed);
            place::call_site(base + at, &were[i], ours[i])?;
        }
    }
    Ok(())
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_WATER_STEP", "waves in shallow water go by the clock", place);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_of_water_takes_a_second_at_any_rate() {
        for rate in [30.0_f32, 48.0, 60.0, 144.0] {
            let all: f32 = (0..(10.0 * rate) as u32).map(|_| step(1.0 / rate)).sum();
            assert!((all - 10.0).abs() < 0.05, "{rate}: {all}");
        }
        assert_eq!((step(0.5), step(0.0)), (TITLES, 0.001));
    }

    /// Both are told the step, one in the register and one at its address.
    #[test]
    fn the_two_are_told_the_step() {
        extern "system" fn in_xmm3(_: f32, _: f32, _: f32, step: f32) -> f32 {
            step
        }
        extern "system" fn at_r9(_: usize, _: usize, _: usize, step: *const f32) -> f32 {
            // SAFETY: the test's own number.
            unsafe { *step }
        }
        // (What the guard keeps is one for all tests: none that places it runs meanwhile.)
        let _alone = crate::guard::testing::Image::new();
        STEP.store(0.0125_f32.to_bits(), Relaxed);
        ORIGINALS[1].store(in_xmm3 as *const () as usize, Relaxed);
        ORIGINALS[2].store(at_r9 as *const () as usize, Relaxed);
        let mut given = 1.0 / 30.0;
        // SAFETY: with the arguments of the two above, which they pass on.
        unsafe {
            let begins: extern "system" fn(f32, f32, f32, f32) -> f32 = std::mem::transmute(begins as *const ());
            let goes: extern "system" fn(usize, usize, usize, *mut f32) -> f32 = std::mem::transmute(goes as *const ());
            assert_eq!((begins(0.0, 0.0, 0.0, 1.0), goes(0, 0, 0, &raw mut given)), (0.0125, 0.0125));
        }
        assert_eq!(given, 0.0125);
    }
}
