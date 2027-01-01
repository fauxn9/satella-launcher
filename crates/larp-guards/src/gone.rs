//! Six places where the title goes on with a thing that is gone by then, because another thread let go of it in between, or that was never there. Each
//! reads through an address of 0 and the title ends with `0xc0000005`. Here such a thing is passed over, each time by a way the title itself has:
//!
//! - **A road junction** (`LARP_JUNCTION_GUARD`, `read 0x8c` at title+0x4f4a401): how far a vehicle is from its junction, and when it will be there.
//!   The entrance it takes is looked up, and there is none once the junctions of a place the player was taken from are let go. The title's other callers
//!   ask for that; these four reads do not. Without one it goes on as for a vehicle that has no entrance, or with its "not known".
//! - **The ground under a wheel** (`LARP_WHEEL_GUARD`, `read 0x38` at title+0x26ea7a): what a wheel stands on is kept as a number and looked up each time.
//!   At three places an empty entry is asked for, at the fourth it is passed on. The wheel then stands on ground that does not move.
//! - **A part of an object** (`LARP_PART_GUARD`, `read 0x58` at title+0xf4e711): the title asks whether it is there, leaves one test of it out, and reads it
//!   all the same. It goes on with the next part, as it does where the part's own thing is gone.
//! - **A request** (`LARP_REQUEST_GUARD`, `read 0x28` at title+0x1ec8c3d): the title goes through its open requests again and again. Between its look whether
//!   one still holds something and the use of that, whoever was told of it can have emptied it. Its next turn finds it empty, for which it has a way.
//! - **A list of work** (`LARP_WORK_LIST_GUARD`): one of the title's jobs goes round the queues that still have work of the card's in them, 64 at the most,
//!   and takes out those that are through. Whether to go round again it asks of a count all threads share: when another gives a queue work just as the last
//!   one is taken out, it goes on with an empty list and moves eight bytes less than nothing, past the end of its stack. The job ends with its list now.
//! - **The stop of a loading that stands** (`LARP_LOADING_STOP`, `int3` at title+0x2279daa): while the title holds the game until all around a point is in, it
//!   stops itself if nothing came in since its last look. On a PC that is a slow disk or a full card, and what it waits for still comes. It waits on.
//!
//! Each place is compared before it is changed, and nothing else happens as long as nothing is gone.
//!
//! From Tequila 1.1.0 (recompdev, GPL-3.0-or-later): `junctionguard.rs`, `wheelguard.rs`, `crashguard.rs` (the part, Elinchi), `requests.rs`, and
//! `uploads.rs` and the stop from Darner (trustno1-coder, `7e3f2378`, `973d06ff`, GPL-3.0-or-later).

use super::code::Code;
use super::place::{self, DetourError};

/// `test rax, rax` and `test rdx, rdx`.
const RAX: [u8; 3] = [0x48, 0x85, 0xc0];
const RDX: [u8; 3] = [0x48, 0x85, 0xd2];

/// A place where a register may be 0, and where the title goes on if it is.
struct Gone {
    at: usize,
    code: Code,
    /// The test of that register.
    test: [u8; 3],
    /// What of the title's own instructions comes before the test, and what after it.
    first: fn(&[u8]) -> Vec<u8>,
    then: fn(&[u8]) -> Vec<u8>,
    without: usize,
}

fn nothing(_: &[u8]) -> Vec<u8> {
    Vec::new()
}

fn all(code: &[u8]) -> Vec<u8> {
    code.to_vec()
}

/// The two reads at the wheel, whose second is from the stack, which stands 8 lower in the stub.
fn of_the_wheel(code: &[u8]) -> Vec<u8> {
    let mut code = code.to_vec();
    *code.last_mut().expect("eight bytes") += 8;
    code
}

/// `vdivss xmm0, xmm0, [rax+8ch]`, twice; `vsubss xmm6, xmm6, [rax+8ch]`; `vmovss xmm0, [rax+8ch]`.
const DIVIDED: Code = Code::new(8, 0xc2d8_f11c_bbc7_75fc);
const JUNCTION: [Gone; 4] = [
    // The time to a junction whose distance is known: it stays as the caller set it.
    Gone { at: 0x4f4_a401, code: DIVIDED, test: RAX, first: nothing, then: all, without: 0x4f4_a419 },
    // The distance of a vehicle that is not on its way in yet: not known.
    Gone { at: 0x4f4_a598, code: Code::new(8, 0xbea4_d299_1a9b_df4e), test: RAX, first: nothing, then: all, without: 0x4f4_a4a3 },
    // The time to it, looked up anew: not known.
    Gone { at: 0x4f4_a5bb, code: DIVIDED, test: RAX, first: nothing, then: all, without: 0x4f4_a4a3 },
    // A vehicle at the first node of its way: as one without an entrance.
    Gone { at: 0x4f4_a603, code: Code::new(8, 0x44f4_35b2_0cba_5bc2), test: RAX, first: nothing, then: all, without: 0x4f4_a742 },
];
/// `mov rdx, [rax+rcx]; mov ecx, [rsp+30h]`: the entry, and an argument of the call behind it; and the next step for a wheel on ground that does not move.
const WHEEL: [Gone; 1] =
    [Gone { at: 0x2c_7b38, code: Code::new(8, 0xa300_b29c_fad2_02c3), test: RDX, first: of_the_wheel, then: nothing, without: 0x2c_7812 }];
/// `test rax, rax; je` past one test of the part, to where it is read all the same; and the title's next part.
const PART: [Gone; 1] =
    [Gone { at: 0xf4_e6fd, code: Code::new(5, 0x7d92_decf_0930_8657), test: RAX, first: nothing, then: nothing, without: 0xf4_e887 }];

/// What stands in for the title's instructions `old` at a place: the two parts of them around the test. The return goes to behind the call the place
/// becomes, or to `without` if the register is 0. Nothing behind any of the places, on either way, uses the flags.
fn stub(gone: &Gone, old: &[u8]) -> Vec<u8> {
    let (first, then) = ((gone.first)(old), (gone.then)(old));
    let mut code = first;
    code.extend(gone.test);
    code.extend([0x74, then.len() as u8 + 1]); // jz past the rest and its return
    code.extend(&then);
    code.push(0xc3); // ret
    code.extend([0x48, 0x81, 0x04, 0x24]); // add qword [rsp], ...
    code.extend((gone.without as i32 - (gone.at as i32 + 5)).to_le_bytes());
    code.push(0xc3); // ret
    code
}

/// Puts a stub at each, if all of them are the code known here.
///
/// # Safety
/// The title of [`super::BUILD`] is mapped at `base`, and none of its code runs yet.
unsafe fn pass_over(base: usize, places: &[Gone]) -> Result<(), DetourError> {
    for gone in places {
        // SAFETY: inside the mapped title.
        if unsafe { gone.code.read(base + gone.at) }.is_none() {
            return Err(DetourError::OtherCode(base + gone.at));
        }
    }
    for gone in places {
        // SAFETY: as above; whole instructions, entered at the first alone.
        unsafe {
            let old = gone.code.read(base + gone.at).ok_or(DetourError::OtherCode(base + gone.at))?;
            place::call_stub(base + gone.at, &gone.code, &stub(gone, &old))?;
        }
    }
    Ok(())
}

unsafe fn junction(base: usize) -> Result<(), DetourError> {
    // SAFETY: this function's contract, [`pass_over`]'s. The same for the next two.
    unsafe { pass_over(base, &JUNCTION) }
}

unsafe fn wheel(base: usize) -> Result<(), DetourError> {
    // SAFETY: as above.
    unsafe { pass_over(base, &WHEEL) }
}

unsafe fn part(base: usize) -> Result<(), DetourError> {
    // SAFETY: as above.
    unsafe { pass_over(base, &PART) }
}

/// Where the title reads what a request holds for the last time, sets a mask up in r12 and passes over what has a bit set at 28h.
const REQUEST: (usize, Code) = (0x1ec_8c2f, Code::new(24, 0x24d9_ae89_7b8b_9a8e));
/// The same, and passes over nothing too. (rbp is 1_0000_0000h on every way to here, and one less than 0 has the sign the jump goes by.)
const REQUEST_HELD: [u8; 24] = [
    0x48, 0x8b, 0x47, 0x10, // mov rax, [rdi+10h]
    0x4c, 0x6b, 0xe5, 0xff, // imul r12, rbp, -1
    0x48, 0xff, 0xc8, // dec rax
    0x78, 0x04, // js the jump
    0x80, 0x78, 0x29, 0x00, // cmp byte [rax+29h], 0
    0x0f, 0x88, 0x0d, 0x01, 0x00, 0x00, // the jump: js the next
    0x90,
];

unsafe fn request(base: usize) -> Result<(), DetourError> {
    // SAFETY: as [`pass_over`]'s; whole instructions, entered at the first alone.
    unsafe { place::patch(base + REQUEST.0, &REQUEST.1, &REQUEST_HELD) }
}

/// Where a queue is out and the list gets shorter by one; the end of the job is right behind it.
const WORK_LIST: (usize, Code) = (0x53f_eb7b, Code::new(10, 0x3fa5_0dfe_3042_7272));
const WORK_LIST_ENDS: [u8; 10] = [
    0xff, 0x4e, 0x04, // dec dword [rsi+4]
    0x8b, 0x46, 0x04, // mov eax, [rsi+4]
    0x75, 0xb1, // jnz on
    0x66, 0x90,
];

unsafe fn work_list(base: usize) -> Result<(), DetourError> {
    // SAFETY: as above.
    unsafe { place::patch(base + WORK_LIST.0, &WORK_LIST.1, &WORK_LIST_ENDS) }
}

/// `int3; jmp` on with the turn.
const LOADING_STOP: (usize, Code) = (0x227_9daa, Code::new(2, 0x0acb_b507_b71f_cc00));

unsafe fn loading_stop(base: usize) -> Result<(), DetourError> {
    // SAFETY: as above; one instruction of one byte becomes another, and the jump behind it stays.
    unsafe {
        let old = LOADING_STOP.1.read(base + LOADING_STOP.0).ok_or(DetourError::OtherCode(base + LOADING_STOP.0))?;
        place::patch(base + LOADING_STOP.0, &LOADING_STOP.1, &[0x90, old[1]])
    }
}

type Change = (&'static str, &'static str, unsafe fn(usize) -> Result<(), DetourError>);
const CHANGES: [Change; 6] = [
    ("LARP_JUNCTION_GUARD", "a vehicle whose junction is gone goes on without it", junction),
    ("LARP_WHEEL_GUARD", "a wheel whose ground is gone stands on ground that does not move", wheel),
    ("LARP_PART_GUARD", "a part of an object that is gone is passed over", part),
    ("LARP_REQUEST_GUARD", "a request that was emptied is passed over", request),
    ("LARP_WORK_LIST_GUARD", "a list of work ends with its last queue", work_list),
    ("LARP_LOADING_STOP", "a loading that stands does not end the game", loading_stop),
];

/// Makes the six in the image at `base`, if it is the build they are for, but for those switched off. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    for (switch, what, put) in CHANGES {
        super::guard::install(blake3_hex, base, switch, what, put);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree};

    /// Runs `code`, whole functions that keep what a function has to keep, with two arguments.
    fn run(code: &[u8], a: usize, b: usize) -> u64 {
        // SAFETY: a page of the test's own with the code in it.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), code.len(), MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
            assert!(!page.is_null());
            page.cast::<u8>().copy_from_nonoverlapping(code.as_ptr(), code.len());
            let f: extern "system" fn(usize, usize) -> u64 = std::mem::transmute(page);
            let said = f(a, b);
            VirtualFree(page, 0, MEM_RELEASE);
            said
        }
    }

    /// Which way the stub of a place goes (1: behind it, 2: the way without), with rdx and rcx as it left them: called as the title would, with rax `rax`,
    /// rcx 0 and 0x1234 in the argument at [rsp+30h].
    fn goes(test: [u8; 3], first: fn(&[u8]) -> Vec<u8>, then: fn(&[u8]) -> Vec<u8>, old: &[u8], rax: usize) -> [u64; 3] {
        let mut code = vec![0xcc_u8; 0x200];
        // push rbx; sub rsp, 40h; mov dword [rsp+30h], 1234h; mov rax, rcx; mov rbx, rdx; xor ecx, ecx
        let head = [0x53, 0x48, 0x83, 0xec, 0x40, 0xc7, 0x44, 0x24, 0x30, 0x34, 0x12, 0, 0, 0x48, 0x89, 0xc8, 0x48, 0x89, 0xd3, 0x31, 0xc9];
        let call = head.len();
        code[..call].copy_from_slice(&head);
        code[call] = 0xe8;
        code[call + 1..call + 5].copy_from_slice(&(0x100 - (call as i32 + 5)).to_le_bytes());
        // mov eax, way; mov [rbx], rax; mov [rbx+8], rdx; mov [rbx+10h], rcx; add rsp, 40h; pop rbx; ret
        let out = |way: u8| [0xb8, way, 0, 0, 0, 0x48, 0x89, 0x03, 0x48, 0x89, 0x53, 0x08, 0x48, 0x89, 0x4b, 0x10, 0x48, 0x83, 0xc4, 0x40, 0x5b, 0xc3];
        code[call + 5..call + 27].copy_from_slice(&out(1));
        code[0x80..0x96].copy_from_slice(&out(2));
        let stub = stub(&Gone { at: call, code: Code::of(old), test, first, then, without: 0x80 }, old);
        code[0x100..0x100 + stub.len()].copy_from_slice(&stub);
        let mut said = [0u64; 3];
        run(&code, rax, said.as_mut_ptr() as usize);
        said
    }

    #[test]
    fn what_is_there_goes_on_and_what_is_gone_is_passed_over() {
        let held = [0x5678_u64; 32];
        let there = held.as_ptr() as usize;
        // vmovss xmm0, [rax+8ch], as at a junction; test rax, rax; je, as at a part.
        let read = [0xc5, 0xfa, 0x10, 0x80, 0x8c, 0, 0, 0];
        assert_eq!((goes(RAX, nothing, all, &read, there)[0], goes(RAX, nothing, all, &read, 0)[0]), (1, 2));
        let asked = [0x48, 0x85, 0xc0, 0x74, 0x0f];
        assert_eq!((goes(RAX, nothing, nothing, &asked, there)[0], goes(RAX, nothing, nothing, &asked, 0)[0]), (1, 2));
        // mov rdx, [rax+rcx]; mov ecx, [rsp+30h], as at a wheel: the argument is the caller's.
        let (wheel, none) = ([0x48, 0x8b, 0x14, 0x08, 0x8b, 0x4c, 0x24, 0x30], 0u64);
        assert_eq!(goes(RDX, of_the_wheel, nothing, &wheel, there), [1, 0x5678, 0x1234]);
        assert_eq!(goes(RDX, of_the_wheel, nothing, &wheel, &raw const none as usize)[0], 2);
    }

    #[test]
    fn an_emptied_request_is_passed_over_and_the_others_go_as_before() {
        const MASK: u64 = 0xffff_ffff_0000_0000;
        // push rdi; push rbp; push r12; mov rdi, rcx; mov rbp, 100000000h; the bytes; xor ecx, ecx; the end
        let mut code = vec![0x57, 0x55, 0x41, 0x54, 0x48, 0x89, 0xcf, 0x48, 0xbd, 0, 0, 0, 0, 1, 0, 0, 0];
        code.extend(REQUEST_HELD);
        // mov [rdx], r12; mov eax, ecx; pop r12; pop rbp; pop rdi; ret
        let end = [0x4c, 0x89, 0x22, 0x89, 0xc8, 0x41, 0x5c, 0x5d, 0x5f, 0xc3];
        let next = code.len() + 0x10c;
        code.extend([0x31, 0xc9]);
        code.extend(end);
        code.resize(next, 0xcc);
        code.extend([0xb9, 1, 0, 0, 0]);
        code.extend(end);
        let goes = |request: &[usize; 3]| {
            let mut mask = 0u64;
            (run(&code, request.as_ptr() as usize, &raw mut mask as usize) as u32, mask)
        };
        for (state, passes) in [(0u8, 0), (1, 0), (0x7f, 0), (0x80, 1), (0xff, 1)] {
            let mut held = [0u8; 64];
            // (The bytes beside it say the other thing.)
            (held[0x27], held[0x28], held[0x29]) = (!state, state, !state);
            assert_eq!(goes(&[0, 0, held.as_ptr() as usize]), (passes, MASK), "{state:#x}");
        }
        assert_eq!(goes(&[0, 0, 0]), (1, MASK));
    }

    #[test]
    fn a_list_ends_when_the_last_is_out() {
        const FROM: usize = 0x60;
        // push rsi; mov rsi, rcx; jmp to the bytes. On (47h before them, as in the title): bts rax, 32; pop rsi; ret. The end: pop rsi; ret.
        let mut code = vec![0x56, 0x48, 0x89, 0xce, 0xeb, (FROM - 6) as u8];
        code.resize(FROM - 0x47, 0xcc);
        code.extend([0x48, 0x0f, 0xba, 0xe8, 0x20, 0x5e, 0xc3]);
        code.resize(FROM, 0xcc);
        code.extend(WORK_LIST_ENDS);
        code.extend([0x5e, 0xc3]);
        for count in [64_u32, 3, 2, 1] {
            let mut list = [64, count];
            let said = run(&code, list.as_mut_ptr() as usize, 0);
            assert_eq!((said >> 32 == 1, said as u32, list), (count > 1, count - 1, [64, count - 1]));
        }
    }

    #[test]
    fn a_place_is_as_long_as_what_goes_in() {
        assert_eq!((REQUEST.1.length(), WORK_LIST.1.length()), (REQUEST_HELD.len(), WORK_LIST_ENDS.len()));
        assert!(JUNCTION.iter().chain(&WHEEL).chain(&PART).all(|gone| (5..=8).contains(&gone.code.length())));
    }

    /// Where one place of several is other code, none is changed.
    #[test]
    fn other_code_is_left_alone() {
        let image = super::super::guard::testing::Image::new();
        for gone in &JUNCTION {
            image.write(gone.at, &[0x90; 8]);
        }
        // SAFETY: the test's own image, of which nothing runs.
        assert!(unsafe { junction(image.base()) }.is_err());
        assert!(JUNCTION.iter().all(|gone| image.read(gone.at, 8) == [0x90; 8]));
    }
}
