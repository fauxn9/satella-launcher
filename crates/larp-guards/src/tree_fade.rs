//! Trees change over more slowly (`LARP_TREE_FADE`, `LARP_TREE_FAR_FADE`).
//!
//! A tree is a model when it is near and a flat picture beyond that, and the one fades into the other while the camera goes 5 m: at the wheel of a car that is
//! a quarter of a second, and trees seem to jump. Farther out the pictures give way to one rough model for many trees, over a length of its own.
//!
//! The card's program for batches of trees (`CS_Tree_BatchCull`) is told the 5 m: a picture comes in from that much before the place where it stands alone,
//! and the model goes out by as much. Here it is told 10 m. The place itself stays, so a picture is there sooner and no model has to last longer; what the two
//! show still adds up to one tree. The change farther out is twice as long in the same way, from nearer to where it ended before.
//!
//! Both on by default. `LARP_TREE_FADE=0` (or `off`) leaves the title's 5 m, `LARP_TREE_FAR_FADE=0` its length farther out. From Tequila 1.1.0 (`tree_fade.rs`:
//! Marc Mas, and recompdev after larp-more-better's pull request 1128 by brunofgmag, whose place is VODKA's by 0xcreate0), all GPL-3.0-or-later. There the
//! second takes every question for a setting; here it is the one call that asks for this length.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use super::code::Code;
use super::place::{self, DetourError};

/// `vmovss xmm0, dword ptr [r15 + 334h]`: the length of the near change, for a batch of trees alone.
const NEAR: (usize, Code) = (0x35a_40d8, Code::new(9, 0x8a9f_2498_f21d_6f84));
/// The title's own number 10.0, in its constants.
const TEN: usize = 0x615_9bd0;
/// The call that asks for the setting `imposter.trees.SLODFadeLength`, once when the title starts, and the function that answers.
const ASKS: (usize, Code) = (0x578_16d4, Code::new(5, 0x207b_0d93_e7bf_1c87));
const ANSWERS: usize = 0x501_aca0;
/// How many times as long the change farther out is.
const TIMES: f32 = 2.0;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

/// `vmovss xmm0, dword ptr [number]; nop`, for the nine bytes at `at`, if the number is within reach.
fn load(at: usize, number: usize) -> Option<[u8; 9]> {
    let far = i32::try_from(number as i64 - (at + 8) as i64).ok()?.to_le_bytes();
    Some([0xc5, 0xfa, 0x10, 0x05, far[0], far[1], far[2], far[3], 0x90])
}

/// The setting by the hash of its name, or `unset` where nobody set it, as the title has it; and here longer.
extern "system" fn far_length(name: u32, unset: f32) -> f32 {
    // SAFETY: the title's function with its own arguments, stored before this could be reached.
    let title = unsafe { std::mem::transmute::<usize, extern "system" fn(u32, f32) -> f32>(ORIGINAL.load(Relaxed)) };
    title(name, unset) * TIMES
}

unsafe fn near(base: usize) -> Result<(), DetourError> {
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet; one instruction for another and a `nop`.
    unsafe {
        if Code::of(&10.0f32.to_le_bytes()).read(base + TEN).is_none() {
            return Err(DetourError::OtherCode(base + TEN));
        }
        let new = load(base + NEAR.0, base + TEN).ok_or(DetourError::OtherCode(base + NEAR.0))?;
        place::patch(base + NEAR.0, &NEAR.1, &new)
    }
}

unsafe fn far(base: usize) -> Result<(), DetourError> {
    // SAFETY: as above; the call goes to ours, which has the title's answer first.
    unsafe {
        let was: [u8; 5] = ASKS.1.read(base + ASKS.0).ok_or(DetourError::OtherCode(base + ASKS.0))?.try_into().expect("a call is five bytes");
        ORIGINAL.store(base + ANSWERS, Relaxed);
        place::call_site(base + ASKS.0, &was, far_length as *const () as usize)
    }
}

/// Puts both in the image at `base`, if it is the build they are for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_TREE_FADE", "trees take 10 m to change from their model to their picture", near);
    super::guard::install(blake3_hex, base, "LARP_TREE_FAR_FADE", "the change of far trees takes twice as long", far);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_is_read_from_where_it_is() {
        let code = load(NEAR.0, TEN).unwrap();
        let far = i32::from_le_bytes(code[4..8].try_into().unwrap());
        assert_eq!((NEAR.0 + 8).wrapping_add_signed(far as isize), TEN);
        assert_eq!((&code[..4], code[8]), (&[0xc5, 0xfa, 0x10, 0x05][..], 0x90));
        assert_eq!(load(0, usize::try_from(i64::from(i32::MAX)).unwrap() + 9), None);
    }

    #[test]
    fn the_far_change_is_twice_the_title_s_answer() {
        extern "system" fn title(name: u32, unset: f32) -> f32 {
            if name == 7 { 30.0 } else { unset }
        }
        // (What the guard keeps is one for all tests: none that places it runs meanwhile.)
        let _alone = crate::guard::testing::Image::new();
        ORIGINAL.store(title as *const () as usize, Relaxed);
        assert_eq!((far_length(7, 20.0), far_length(8, 20.0)), (60.0, 40.0));
    }

    /// As the card's program has it: what a picture shows of itself at `distance`, where it stands alone from `begin` on.
    #[test]
    fn a_longer_change_shows_the_picture_sooner_and_never_less() {
        let shown = |distance: f32, begin: f32, width: f32| ((distance - (begin - width)) / width).clamp(0.0, 1.0);
        for step in 0..400 {
            let distance = step as f32 * 0.5;
            assert!(shown(distance, 120.0, 10.0) >= shown(distance, 120.0, 5.0));
            assert_eq!(shown(distance, 120.0, 10.0) == 1.0, distance >= 120.0);
        }
    }
}
