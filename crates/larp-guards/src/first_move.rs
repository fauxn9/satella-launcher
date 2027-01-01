//! A thing that has just been made has not moved yet (`LARP_FIRST_MOVE`).
//!
//! Where the title updates the place of a thing it keeps the step from the place before, for the records of the traced scene. A new thing has zero for the
//! place before, and gets a real one only behind that line: its first step is its whole place in the world. That stays until the next update, which a thing
//! at rest may never have. Traced shadows forget what they have gathered where the step is large, and stayed grainy on it.
//!
//! The step is zero now where there is no place before.
//!
//! On by default; `LARP_FIRST_MOVE=0` (or `off`) leaves the title's code. From EngineHook (`title_fixes/first_move.rs`, `2070540`, SavageCore; others, Warp
//! among them, had found it, GPL-3.0-or-later).

use super::code::Code;
use super::place::{self, DetourError};

/// Where the step, in `eax`, goes to the thing in `rdi`. What is behind it sets `rcx` anew and asks for no flag.
const KEPT: (usize, Code) = (0x8_fbd8, Code::new(6, 0xf436_f8a6_1824_9ffd));
/// Where the place before is read: at +30h of the matrix in `rsi`, which stays there.
const BEFORE: (usize, Code) = (0x8_fadb, Code::new(5, 0xa356_7093_40a2_879a));

/// Called in place of the store.
const STUB: [u8; 19] = [
    0x48, 0x8B, 0x4E, 0x30, // mov rcx, [rsi+30h]: x and y
    0x48, 0x0B, 0x4E, 0x38, // or rcx, [rsi+38h]: z, and the last, which is zero in a new thing alone
    0x75, 0x02, // jnz to the store
    0x31, 0xC0, // xor eax, eax
    0x89, 0x87, 0xF4, 0x00, 0x00, 0x00, // mov [rdi+0F4h], eax
    0xC3,
];

unsafe fn place(base: usize) -> Result<(), DetourError> {
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet; whole instructions, and a stub that keeps what is used behind it.
    unsafe {
        BEFORE.1.read(base + BEFORE.0).ok_or(DetourError::OtherCode(base + BEFORE.0))?;
        place::call_stub(base + KEPT.0, &KEPT.1, &STUB)
    }
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_FIRST_MOVE", "a thing that has just been made has not moved yet", place);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_without_a_place_before_has_no_step() {
        let image = crate::guard::testing::Image::new();
        // (the matrix, the thing, the step): push rsi; push rdi; mov rsi, rcx; mov rdi, rdx; mov eax, r8d; call the stub; pop rdi; pop rsi; ret.
        image.write(0x1000, &[0x56, 0x57, 0x48, 0x89, 0xCE, 0x48, 0x89, 0xD7, 0x44, 0x89, 0xC0, 0xE8, 0x10, 0, 0, 0, 0x5F, 0x5E, 0xC3]);
        image.write(0x1020, &STUB);
        // SAFETY: the code above, which keeps the registers a function has to.
        let keep = unsafe { std::mem::transmute::<usize, extern "system" fn(*const f32, *mut u32, u32)>(image.base() + 0x1000) };
        let mut thing = [0_u32; 0x40];
        for (before, step) in [([0.0, 0.0, 0.0, 0.0], 0), ([0.0, 0.0, 0.0, 1.0], 77), ([0.0, -3.5, 0.0, 0.0], 77), ([12.0, 0.0, 9.0, 1.0], 77)] {
            let mut matrix = [1.0_f32; 16];
            matrix[12..].copy_from_slice(&before);
            keep(matrix.as_ptr(), thing.as_mut_ptr(), 77);
            assert_eq!(thing[0xF4 / 4], step, "{before:?}");
        }
    }
}
