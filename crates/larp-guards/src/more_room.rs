//! Room in lists and pools of the title that it fills without a look whether a place is left.
//!
//! - **What a picture gives back** (`LARP_RELEASE_LISTS`): the records of the title's card pools, and of its draws, that are free once the picture is
//!   through. Two lists, each for two pictures by turns, of 40,000 places; one more is written over what lies behind them, and the game goes wrong
//!   somewhere else. They move to a block of ours with 262,144 places each (4 MiB).
//! - **The world's objects that are there in full, and things it has by name** (`LARP_OBJECT_ROOM`). What stands around far away is a short entry only;
//!   coming nearer it is made in full, in a pool of 1,500 the title sets up at the start. With none left it stops itself (`int3` at title+0x515566b).
//!   A second pool ends the same way at title+0x3e425da: 40,000 entries of 16 bytes, one for each thing it has by its name while something names it. They
//!   have 3,000 and 60,000 now, 3 MiB more in all. (A handle has 17 bits for a place of the first, and 16 for one of the second.)
//!
//! On by default, each with its switch; nothing else changes as long as the title's own room is enough. Each place is compared first.
//!
//! From Tequila 1.1.0 (recompdev, GPL-3.0-or-later): `release_lists.rs`, by way of Rum from Coroq (`f0fef15e`), and `object_room.rs` from Darner
//! (trustno1-coder, `bc59b57d`), all GPL-3.0-or-later.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::code::Code;
use super::place::{self, DetourError};

/// Places for one picture as the title has them, and as they are here; a picture's part begins with 8 bytes of its own.
const BUILT: usize = 40_000;
const ROOM: usize = 1 << 18;
const HEAD: usize = 8;

const fn part(places: usize) -> usize {
    HEAD + 4 * places
}

/// Bytes of one list: two pictures' parts.
const fn bytes(places: usize) -> usize {
    2 * part(places)
}

/// An instruction of seven bytes, by its first three: the last four are an address from its end on, or a number.
type Use = (usize, [u8; 3]);

struct List {
    what: &'static str,
    /// Where the title has it, and the count of the picture that is being made.
    first: usize,
    count: usize,
    /// `lea` of the list, and `imul` of the picture by the length of its part: where one is put in, and where they are gone through.
    found: [Use; 2],
    stepped: [Use; 2],
}

const LISTS: [List; 2] = [
    List {
        what: "records of its card pools",
        first: 0x8f2_3d30,
        count: 0x8fc_0174,
        found: [(0xb_44b5, [0x4c, 0x8d, 0x0d]), (0x524_4dc6, [0x48, 0x8d, 0x3d])],
        stepped: [(0xb_44d3, [0x4d, 0x69, 0xc0]), (0x524_4de6, [0x48, 0x69, 0xc0])],
    },
    List {
        what: "records of its draws",
        first: 0x8f7_1f50,
        count: 0x8fc_0178,
        found: [(0xb_4485, [0x4c, 0x8d, 0x05]), (0x524_4ea3, [0x48, 0x8d, 0x35])],
        stepped: [(0xb_449a, [0x48, 0x69, 0xd2]), (0x524_4ebd, [0x48, 0x69, 0xc0])],
    },
];

/// What goes through both lists at the end of a picture, by its first three pushes.
const ENDS: (usize, Code) = (0x524_4d50, Code::new(6, 0xfe94_e844_7ef0_8eb7));

static TITLE: AtomicUsize = AtomicUsize::new(0);
static ENDS_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static PAST: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// One instruction: where it is, as it is, and as it becomes.
type Change = (usize, [u8; 7], [u8; 7]);

fn instruction(head: [u8; 3], tail: i32) -> [u8; 7] {
    let mut code = [0; 7];
    code[..3].copy_from_slice(&head);
    code[3..].copy_from_slice(&tail.to_le_bytes());
    code
}

/// All that changes for the lists of the title at `base` to lie in the block at `block`; `None` if that is out of an instruction's reach.
fn changes(base: usize, block: usize) -> Option<Vec<Change>> {
    let aim = |at: usize, head, to: usize| Some(instruction(head, i32::try_from(to as i64 - (at + 7) as i64).ok()?));
    let mut all = Vec::new();
    for (k, list) in LISTS.iter().enumerate() {
        for (rva, head) in list.found {
            let at = base + rva;
            all.push((at, aim(at, head, base + list.first)?, aim(at, head, block + k * bytes(ROOM))?));
        }
        for (rva, head) in list.stepped {
            all.push((base + rva, instruction(head, part(BUILT) as i32), instruction(head, part(ROOM) as i32)));
        }
    }
    Some(all)
}

/// In place of the title's end of a picture, which has no arguments: a list that went past its own room is told.
extern "system" fn ends() {
    let base = TITLE.load(Ordering::Relaxed);
    for (list, past) in LISTS.iter().zip(&PAST) {
        // SAFETY: the title's count, in its mapped image.
        let count = unsafe { ((base + list.count) as *const u32).read_volatile() } as usize;
        if count > BUILT
            && let Some(n) = super::guard::worth_a_line(past)
        {
            tracing::info!(
                "release lists: a picture gave back {count} {}, more than the {BUILT} the title's own list holds; {n} so far (LARP_RELEASE_LISTS)",
                list.what
            );
        }
    }
    // SAFETY: the function as it was, stored before this could be reached.
    unsafe { std::mem::transmute::<usize, extern "system" fn()>(ENDS_ORIGINAL.load(Ordering::Acquire))() };
}

unsafe fn release_lists(base: usize) -> Result<(), DetourError> {
    let block = larp_loader::near_data(base + LISTS[0].first, 2 * bytes(ROOM))?;
    let changes = changes(base, block).ok_or(DetourError::NoRoom(base))?;
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet. All are compared before the first is written, and the lists are
    // empty: the title starts with nothing in them, as the block does.
    unsafe {
        for &(at, was, _) in &changes {
            if std::slice::from_raw_parts(at as *const u8, was.len()) != was {
                return Err(DetourError::OtherCode(at));
            }
        }
        for (k, (at, was, is)) in changes.iter().enumerate() {
            if let Err(e) = place::patch(*at, was, is) {
                for (at, was, is) in &changes[..k] {
                    let _ = place::patch(*at, is, was);
                }
                return Err(e);
            }
        }
        TITLE.store(base, Ordering::Relaxed);
        // (Only told by this: the room is there without it.)
        if let Err(e) = place::detour(base + ENDS.0, &ENDS.1, &[], ends as *const () as usize, &ENDS_ORIGINAL) {
            tracing::warn!("release lists: pictures past {BUILT} are not told: {e}");
        }
    }
    Ok(())
}

/// Where the title asks its list of pools how many places one has, and how many there are now.
const POOLS: [(usize, Code, u32); 2] =
    [(0x5bb_10e0, Code::new(5, 0x4313_ba4b_c665_2816), 3_000), (0x5dc_1020, Code::new(5, 0x9eb4_e563_cc5b_33f4), 60_000)];

/// `mov eax, places`, in place of the question.
const fn says(places: u32) -> [u8; 5] {
    let n = places.to_le_bytes();
    [0xb8, n[0], n[1], n[2], n[3]]
}

unsafe fn object_room(base: usize) -> Result<(), DetourError> {
    for (at, asks, places) in POOLS {
        // SAFETY: as above; a call whose answer is all that is used becomes the answer. Each stands on its own.
        unsafe { place::patch(base + at, &asks, &says(places)) }?;
    }
    Ok(())
}

/// Makes the room in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_RELEASE_LISTS", "the lists of what a picture gives back have room for 262,144 each", release_lists);
    super::guard::install(blake3_hex, base, "LARP_OBJECT_ROOM", "room for 3,000 objects in full and 60,000 things by name", object_room);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::testing::Image;

    #[test]
    fn the_lists_are_as_long_as_the_title_has_them() {
        assert_eq!((part(BUILT), LISTS[1].first - LISTS[0].first), (0x2_7108, bytes(BUILT) + 0x10));
        assert_eq!(part(ROOM) as i32 as usize, part(ROOM));
    }

    /// An image with the title's eight instructions at their places.
    fn image() -> Image {
        let image = Image::new();
        for (at, was, _) in changes(image.base(), image.base()).unwrap() {
            image.write(at - image.base(), &was);
        }
        image
    }

    #[test]
    fn each_goes_to_its_part_of_the_block() {
        let image = image();
        let base = image.base();
        // (Nothing stands at the end of a picture here: that alone is refused.)
        // SAFETY: the test's own image, of which nothing runs.
        unsafe { release_lists(base) }.unwrap();
        let tail = |rva: usize| i32::from_le_bytes(image.read(rva + 3, 4).try_into().unwrap()) as isize;
        let homes = LISTS.each_ref().map(|list| list.found.map(|(rva, _)| (base + rva + 7).wrapping_add_signed(tail(rva))));
        assert!(homes.iter().all(|[a, b]| a == b) && homes[1][0] - homes[0][0] == bytes(ROOM));
        assert!(LISTS.iter().flat_map(|list| list.stepped).all(|(rva, _)| tail(rva) as usize == part(ROOM)));
        // The last place of the last picture's part is ours to write.
        // SAFETY: inside the block.
        unsafe { ((homes[1][0] + bytes(ROOM) - 4) as *mut u32).write_volatile(1) };
    }

    #[test]
    fn other_code_is_left_alone() {
        let image = image();
        let (rva, _) = LISTS[1].stepped[1];
        image.write(rva, &[0x90; 7]);
        let all = || changes(image.base(), image.base()).unwrap().into_iter().map(|(at, was, _)| image.read(at - image.base(), was.len())).collect::<Vec<_>>();
        let before = all();
        // SAFETY: as above.
        assert!(unsafe { release_lists(image.base()) }.is_err());
        assert_eq!(all(), before);
    }

    #[test]
    fn a_pool_is_told_its_places() {
        assert_eq!(says(3_000), [0xb8, 0xb8, 0x0b, 0, 0]);
        // The last place of a handle's bits means none, and the one before ends the list of free ones.
        assert!(POOLS[0].2 > 1_500 && POOLS[0].2 < 0x1_fffe && POOLS[1].2 > 40_000 && POOLS[1].2 < 0xfffe);
    }
}
