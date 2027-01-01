//! The rays of bounced light go on being drawn anew (`LARP_LONG_RAYS`).
//!
//! The title works out the light that comes off walls and floors with a few rays from each of many points on the screen, and smooths what they find over the
//! pictures before. Where a ray goes is drawn by lot from the point's number and a number of the picture. That one goes to 32 and begins again, so the same
//! rays come back about once a second: in a room seen by a still camera the light swells and fades by it, and small bright things flicker.
//!
//! The title has a longer count, to 65,536, for when it adds up a picture over many frames, and the card's programs take either: they put the number into a
//! hash, or look at its lowest bits. Here that longer count stands all the time. It costs nothing.
//!
//! On by default; `LARP_LONG_RAYS=0` (or `off`) leaves the title's code. That the count is this short and shows is from the notes that come with cnf (its
//! `settings.md`, build `ee424ca0e9`, which names the number's address, +0x876A1C0); cnf has its own renderer and no code of it is here.

use super::code::Code;
use super::place::{self, DetourError};

/// Where the title takes the next number: one more, and the mask by which mode it is in. `mov edx, 1Fh` is the short one.
const NEXT: (usize, Code) = (0x22_a494, Code::new(39, 0x23d8_ead4_899f_6e03));
const SHORT: (usize, Code) = (0x22_a4a0, Code::new(5, 0x0ff9_ee42_8c11_4b52));
/// `mov edx, 0FFFFh`, as the title has it in `r8d` for the long one.
const LONG: [u8; 5] = [0xba, 0xff, 0xff, 0, 0];

unsafe fn place(base: usize) -> Result<(), DetourError> {
    // SAFETY: the build the place is for, mapped at `base`, of which nothing runs yet; an instruction for one of its length.
    unsafe {
        NEXT.1.read(base + NEXT.0).ok_or(DetourError::OtherCode(base + NEXT.0))?;
        place::patch(base + SHORT.0, &SHORT.1, &LONG)
    }
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_LONG_RAYS", "the rays of bounced light do not come back every 32 pictures", place);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The short count is the long one's lowest bits, which some programs pick a table by; and it lies in the code that is compared.
    #[test]
    fn the_long_count_goes_on_from_the_short_one() {
        let mask = u32::from_le_bytes(LONG[1..].try_into().unwrap());
        assert_eq!(LONG[0], 0xba);
        let (mut long, mut short) = (0u32, 0u32);
        for _ in 0..100_000 {
            (long, short) = ((long + 1) & mask, (short + 1) & 0x1f);
            assert_eq!(long & 0x1f, short);
        }
        assert!(NEXT.0 < SHORT.0 && SHORT.0 + LONG.len() <= NEXT.0 + 39);
        assert_eq!(SHORT.1, Code::of(&[0xba, 0x1f, 0, 0, 0]));
    }
}
