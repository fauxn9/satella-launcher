//! A photo of the phone is taken once its flash has faded (`LARP_PHOTO_FLASH`).
//!
//! The phone's camera lays white over the picture and asks for the photo at once. That goes one step further in each picture (memory, sizes, the order to
//! copy, the copy), some eight in all, and copies the picture with the white over it. At 30 pictures a second the white is gone by then; the more there are,
//! the more of it is left on the photo.
//!
//! As long as white lies over the picture, the copy is told in the title's own way that there is nothing to copy. The order stands, and the next picture asks
//! again. After a second it is taken all the same.
//!
//! On by default; `LARP_PHOTO_FLASH=0` (or `off`) leaves the title's code. From EngineHook (`title_fixes/photo_flash.rs`, `2070540`, SavageCore), which has
//! the find from Mandy (both GPL-3.0-or-later).

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::code::Code;
use super::place::{self, DetourError};

/// The call of [`COPY`], and a little before it how the white is read.
const CALL: (usize, Code) = (0x17c_1b25, Code::new(5, 0x9b93_aebe_c2cf_c006));
const WHITE_READ: (usize, Code) = (0x17c_1aaa, Code::new(8, 0x497b_4c88_c38c_9557));
/// `u64(picture)`: the photo, if one is ordered.
const COPY: usize = 0x28c_04d0;
/// What that goes on to: `u64(picture or none)`.
const STEP: (usize, Code) = (0x28c_0520, Code::new(14, 0x72eb_0fc7_0dfd_1307));
/// How much white lies over the picture, in what `rdi` names there.
const WHITE: u32 = 0x1_0FF0;
/// Less than one step of 255 is not seen.
const FADED: f32 = 1.0 / 255.0;
/// Something else may be white for long: no photo waits longer.
const MOST: Duration = Duration::from_secs(1);

/// The title's image.
static BASE: AtomicUsize = AtomicUsize::new(0);
static WAIT: Mutex<Wait> = Mutex::new(Wait(None));

/// Since when white lies over the picture.
struct Wait(Option<Instant>);

impl Wait {
    /// Whether a photo of a picture under so much white waits.
    fn waits(&mut self, white: f32, now: Instant) -> bool {
        if white > FADED {
            now.saturating_duration_since(*self.0.get_or_insert(now)) < MOST
        } else {
            self.0 = None;
            false
        }
    }
}

/// In place of the title's call: hands on how white the picture is.
#[unsafe(naked)]
extern "system" fn copy() {
    core::arch::naked_asm!("vmovss xmm1, dword ptr [rdi + {white}]", "jmp {ours}", white = const WHITE, ours = sym faded)
}

extern "system" fn faded(picture: usize, white: f32) -> u64 {
    let waits = WAIT.lock().unwrap_or_else(PoisonError::into_inner).waits(white, Instant::now());
    let (next, picture) = if waits { (STEP.0, 0) } else { (COPY, picture) };
    // SAFETY: the title's own functions in the image this was placed in, each of one argument; nothing is what the first gives the second without an order.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> u64>(BASE.load(Relaxed) + next)(picture) }
}

unsafe fn place(base: usize) -> Result<(), DetourError> {
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet. All are compared before the call is changed.
    unsafe {
        for (at, code) in [WHITE_READ, STEP] {
            code.read(base + at).ok_or(DetourError::OtherCode(base + at))?;
        }
        let was = CALL.1.read(base + CALL.0).ok_or(DetourError::OtherCode(base + CALL.0))?;
        BASE.store(base, Relaxed);
        place::call_site(base + CALL.0, &was.try_into().expect("a call is five bytes"), copy as *const () as usize)
    }
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_PHOTO_FLASH", "a photo of the phone is taken once its flash has faded", place);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_waits_for_the_white_and_not_for_ever() {
        let (mut wait, start) = (Wait(None), Instant::now());
        let after = |ms| start + Duration::from_millis(ms);
        assert!(!wait.waits(0.0, start));
        assert!(wait.waits(1.0, start) && wait.waits(0.2, after(200)));
        assert!(!wait.waits(0.003, after(260)));
        // The next flash has its own second.
        assert!(wait.waits(1.0, after(5_000)) && wait.waits(1.0, after(5_999)));
        assert!(!wait.waits(1.0, after(6_000)));
    }

    #[test]
    fn a_white_picture_is_none_and_another_is_handed_on() {
        let image = crate::guard::testing::Image::new();
        // Each says which it is: mov rax, rcx; add rax, 1000h or 2000h; ret.
        image.write(COPY, &[0x48, 0x89, 0xC8, 0x48, 0x05, 0, 0x10, 0, 0, 0xC3]);
        image.write(STEP.0, &[0x48, 0x89, 0xC8, 0x48, 0x05, 0, 0x20, 0, 0, 0xC3]);
        // (the picture, the state): push rdi; sub rsp, 20h; mov rdi, rdx; mov rax, ours; call rax; add rsp, 20h; pop rdi; ret.
        let ours = (copy as *const () as u64).to_le_bytes();
        image.write(0x1000, &[&[0x57, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xD7, 0x48, 0xB8][..], &ours, &[0xFF, 0xD0, 0x48, 0x83, 0xC4, 0x20, 0x5F, 0xC3]].concat());
        BASE.store(image.base(), Relaxed);
        // SAFETY: the code above, which keeps the registers a function has to.
        let call = unsafe { std::mem::transmute::<usize, extern "system" fn(usize, *const f32) -> u64>(image.base() + 0x1000) };
        let mut state = vec![0.0_f32; WHITE as usize / 4 + 1];
        assert_eq!(call(7, state.as_ptr()), 0x1007);
        state[WHITE as usize / 4] = 0.9;
        assert_eq!(call(7, state.as_ptr()), 0x2000);
        state[WHITE as usize / 4] = 0.0;
        assert_eq!(call(7, state.as_ptr()), 0x1007);
    }
}
