//! No two lamps of a picture draw their shadows into one map (`LARP_LAMP_MAPS`).
//!
//! A picture has twenty shadow maps for lamps: two large ones, ten of middle size and eight small ones, in this order. The title counts the lamps of each
//! size and gives each the map "end of its size less its number". A lamp too many is refused among the large and the middle ones, and taken among the small
//! ones: the ninth gets the map of the first middle lamp, the tenth that of the second. Both draw into it and both read it, so one of the two lamps goes dark
//! or has a stranger's shadows.
//!
//! A small lamp past the eighth now takes the middle maps from their other end. There are seventeen lamps in a picture at most, and a small and a middle one
//! would need nineteen to meet. Every other lamp keeps its map, and no more maps are drawn than before.
//!
//! On by default; `LARP_LAMP_MAPS=0` (or `off`) leaves the title's code. From EngineHook (`title_fixes/lamp_maps.rs`, `2070540`, SavageCore,
//! GPL-3.0-or-later).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use super::code::Code;
use super::place::{self, DetourError};

/// `u32(u8 size)`: how many lamps of the size there are so far, with the one that asks.
const COUNT: (usize, Code) = (0x4fc_4fe0, Code::new(14, 0x9ee9_ebe6_67ff_86e1));
/// The two places that take the answer from the end of the size.
const CALLS: [(usize, Code); 2] =
    [(0x151_99dd, Code::new(5, 0x5b13_0669_33af_dc69)), (0x328_1864, Code::new(5, 0x87e0_a1f0_ad32_2376))];
/// `[u16; 4]`: the maps of each size. 1: small, 2: middle, 3: large.
const MAPS: usize = 0x84a_59f8;
const SMALL: u8 = 1;

/// The title's image.
static BASE: AtomicUsize = AtomicUsize::new(0);

/// What is to be taken from the end of the size for its lamp `n`.
fn number(size: u8, n: u32, maps: [u16; 4]) -> u32 {
    let [_, small, middle, _] = maps.map(u32::from);
    // The end of the small ones is "large + middle + small", and the map wanted "large + (n - small - 1)". (More than there are maps: the title's.)
    if size == SMALL && n > small && n <= small + middle { 2 * small + middle + 1 - n } else { n }
}

/// In place of the title's two calls.
extern "system" fn count(size: u8) -> u32 {
    let base = BASE.load(Relaxed);
    // SAFETY: the title's own function and table in the image this was placed in, on the thread that gives the lamps their maps.
    let (n, maps) = unsafe {
        let count: extern "system" fn(u8) -> u32 = std::mem::transmute(base + COUNT.0);
        (count(size), ((base + MAPS) as *const [u16; 4]).read_unaligned())
    };
    let ours = number(size, n, maps);
    if ours != n {
        static TIMES: AtomicU64 = AtomicU64::new(0);
        if let Some(times) = super::guard::worth_a_line(&TIMES) {
            tracing::debug!("lamp maps: a small lamp takes a map no other has; {times} so far (LARP_LAMP_MAPS)");
        }
    }
    ours
}

unsafe fn place(base: usize) -> Result<(), DetourError> {
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet. All are compared before one is changed.
    unsafe {
        COUNT.1.read(base + COUNT.0).ok_or(DetourError::OtherCode(base + COUNT.0))?;
        let mut were = [[0u8; 5]; 2];
        for (was, (at, code)) in were.iter_mut().zip(CALLS) {
            *was = code.read(base + at).ok_or(DetourError::OtherCode(base + at))?.try_into().expect("a call is five bytes");
        }
        BASE.store(base, Relaxed);
        for (was, (at, _)) in were.iter().zip(CALLS) {
            place::call_site(base + at, was, count as *const () as usize)?;
        }
    }
    Ok(())
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_LAMP_MAPS", "no two lamps of a picture draw their shadows into one map", place);
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEIRS: [u16; 4] = [0, 8, 10, 2];

    /// The map of lamp `n` of a size, as the title works it out of the number.
    fn map(size: u8, n: u32) -> u32 {
        let [_, small, middle, large] = THEIRS.map(u32::from);
        let end = [0, large + middle + small, large + middle, large][usize::from(size)];
        end - number(size, n, THEIRS)
    }

    #[test]
    fn no_two_of_the_lamps_that_fit_in_a_picture_share_a_map() {
        for small in 0..=17 {
            for middle in 0..=(17 - small).min(10) {
                for large in 0..=(17 - small - middle).min(2) {
                    let mut maps: Vec<u32> = [(1, small), (2, middle), (3, large)].into_iter().flat_map(|(size, n)| (1..=n).map(move |n| map(size, n))).collect();
                    maps.sort_unstable();
                    assert!(maps.windows(2).all(|two| two[0] != two[1]) && maps.iter().all(|&map| map < 20), "{small} {middle} {large}: {maps:?}");
                }
            }
        }
    }

    #[test]
    fn a_lamp_that_has_a_map_of_its_size_keeps_it() {
        for (size, most) in [(1, 8), (2, 10), (3, 2)] {
            assert!((1..=most).all(|n| number(size, n, THEIRS) == n));
        }
        assert_eq!((map(1, 8), map(1, 9), map(1, 10), map(2, 1)), (12, 2, 3, 11));
        assert_eq!(number(1, 19, THEIRS), 19);
    }

    #[test]
    fn the_titles_count_is_asked() {
        let image = crate::guard::testing::Image::new();
        image.write(COUNT.0, &[0xB8, 9, 0, 0, 0, 0xC3]); // mov eax, 9; ret
        image.write(MAPS, &[0, 0, 8, 0, 10, 0, 2, 0]);
        BASE.store(image.base(), Relaxed);
        assert_eq!((count(1), count(2)), (18, 9));
    }
}
