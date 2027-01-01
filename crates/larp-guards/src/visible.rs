//! What is seen in a picture goes into two lists without a look whether a place is left (`LARP_VISIBLE_ROOM`).
//!
//! The title's jobs write down what they found to be in view, each as it goes: 47,500 objects at the most, and 5,500 lots of them. One object more is
//! written over the address of the next free place, one lot more over the count of the lots, and from there on the title writes anywhere.
//!
//! Here a job claims its places before it writes, and what does not fit is left out of that one picture. Jobs write at the same time: a claim is made
//! first and the title's own numbers are read after it, so that all who wrote before are in one or the other. Nothing else changes as long as there is room.
//!
//! On by default; `LARP_VISIBLE_ROOM=0` (or `off`) leaves the title's code. From Tequila 1.1.0 (`visible.rs`, recompdev), who has it from LarpSandwich Native
//! (MochaMishu), after Darner (trustno1-coder), VK (grosterr) and sanleesam, all GPL-3.0-or-later.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::*};

use super::code::Code;
use super::place::{self, DetourError};

/// The function that writes one object down, and the one that writes a lot of them, each by its first pushes and the instruction behind them.
const ONE: (usize, Code) = (0x25e_6310, Code::new(8, 0x7c2f_bb71_ea54_ebd9));
const LOT: (usize, Code) = (0x4f2_aad0, Code::new(7, 0xe38b_79e4_3fe6_f432));
/// Where a job has the address of its list's next free place.
const NEXT_OF_JOB: usize = 0x2_8578;
/// The lots and behind them their count; the objects and behind them the address of the next free place.
const LOTS: usize = 0x93f_6820;
const COUNT: usize = 0x940_bfe0;
const OBJECTS: usize = 0x940_bff0;
const NEXT: usize = 0x957_f170;
const OBJECT: usize = 32;
const MOST_OBJECTS: usize = (NEXT - OBJECTS) / OBJECT;
const MOST_LOTS: usize = (COUNT - LOTS) / 16;
/// No job finds more at a time.
const MOST_OF_A_JOB: u32 = 320;

static TITLE: AtomicUsize = AtomicUsize::new(0);
static ORIGINALS: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
/// What is claimed and may not be written yet: objects in the lower half, lots in the upper.
static CLAIMED: AtomicU64 = AtomicU64::new(0);
static LEFT_OUT: AtomicU64 = AtomicU64::new(0);

/// How many objects are written down where the next goes to `next`; all there can be if it goes nowhere.
fn objects(base: usize, next: usize) -> usize {
    let bytes = next.wrapping_sub(base + OBJECTS);
    if bytes <= NEXT - OBJECTS && bytes.is_multiple_of(OBJECT) { bytes / OBJECT } else { MOST_OBJECTS }
}

/// The objects and lots written down so far in the title at `base`.
fn written(base: usize) -> (usize, usize) {
    // SAFETY: two aligned numbers of the mapped title, which its jobs change as these do.
    unsafe { (objects(base, (*((base + NEXT) as *const AtomicUsize)).load(SeqCst)), (*((base + COUNT) as *const AtomicU32)).load(SeqCst) as usize) }
}

/// Places of a job's, until it is through.
struct Claim<'a> {
    all: &'a AtomicU64,
    mine: u64,
    /// How many objects fit.
    fit: u32,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.all.fetch_sub(self.mine, SeqCst);
    }
}

fn claim(all: &AtomicU64, wanted: u32, lot: bool, written: impl FnOnce() -> (usize, usize)) -> Claim<'_> {
    let wanted = wanted.min(MOST_OF_A_JOB);
    let mine = u64::from(wanted) | u64::from(lot) << 32;
    let others = all.fetch_add(mine, SeqCst);
    let (objects, lots) = written();
    let free = MOST_OBJECTS.saturating_sub(objects + others as u32 as usize);
    let no_lot = lot && lots + (others >> 32) as usize >= MOST_LOTS;
    Claim { all, mine, fit: if no_lot { 0 } else { wanted.min(free as u32) } }
}

fn left_out(objects: u32) {
    if let Some(n) = super::guard::worth_a_line(&LEFT_OUT) {
        tracing::warn!("visible objects: {objects} found no place in a picture's list and are not in that picture; {n} times so far (LARP_VISIBLE_ROOM)");
    }
}

/// In place of the title's for one object. (Neither of its two callers looks at the answer.)
extern "system" fn one(object: usize) -> usize {
    let base = TITLE.load(Acquire);
    let claim = claim(&CLAIMED, 1, false, || written(base));
    if claim.fit == 0 {
        left_out(1);
        return 0;
    }
    // SAFETY: the function as it was, stored before this could be reached.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(ORIGINALS[0].load(Acquire))(object) }
}

/// In place of the title's for a lot: `job` is where its list is named, `lot` how many there are, in its second word, and then they.
extern "system" fn lot(job: *const usize, lot: *mut u32) -> usize {
    // SAFETY: as above; a lot is its caller's alone, and only with something in it does the title read the job.
    unsafe {
        let original: extern "system" fn(*const usize, *mut u32) -> usize = std::mem::transmute(ORIGINALS[1].load(Acquire));
        let (base, found) = (TITLE.load(Acquire), lot.add(1).read());
        if found == 0 || ((*job + NEXT_OF_JOB) as *const usize).read() != base + NEXT {
            return original(job, lot);
        }
        let claim = claim(&CLAIMED, found, true, || written(base));
        if claim.fit < found {
            // (With none the title writes nothing.)
            lot.add(1).write(claim.fit);
            left_out(found - claim.fit);
        }
        original(job, lot)
    }
}

unsafe fn place(base: usize) -> Result<(), DetourError> {
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet; both are compared before one is changed, and each holds without
    // the other.
    unsafe {
        for (at, code) in [ONE, LOT] {
            code.read(base + at).ok_or(DetourError::OtherCode(base + at))?;
        }
        TITLE.store(base, Release);
        place::detour(base + ONE.0, &ONE.1, &[], one as *const () as usize, &ORIGINALS[0])?;
        place::detour(base + LOT.0, &LOT.1, &[], lot as *const () as usize, &ORIGINALS[1])
    }
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_VISIBLE_ROOM", "the lists of what is seen in a picture end where their room does", place);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_that_is_no_place_leaves_no_room() {
        let base = 0x1_4000_0000;
        assert_eq!((MOST_OBJECTS, MOST_LOTS), (47_500, 5_500));
        assert_eq!((objects(base, base + OBJECTS), objects(base, base + NEXT - OBJECT)), (0, 47_499));
        for next in [0, base + OBJECTS - OBJECT, base + OBJECTS + 1, base + NEXT, base + NEXT + OBJECT, usize::MAX] {
            assert_eq!(objects(base, next), MOST_OBJECTS);
        }
    }

    #[test]
    fn a_claim_gets_what_is_left_and_is_given_back() {
        let all = AtomicU64::new(0);
        let fits = |n, lot, objects, lots| claim(&all, n, lot, || (objects, lots)).fit;
        assert_eq!((fits(320, true, 47_180, 0), fits(320, true, 47_181, 0), fits(u32::MAX, true, 0, 0)), (320, 319, 320));
        assert_eq!((fits(1, true, 0, u32::MAX as usize), fits(1, false, 0, MOST_LOTS)), (0, 1));
        let (a, b) = (claim(&all, 320, true, || (47_000, 5_498)), claim(&all, 320, true, || (47_000, 5_498)));
        assert_eq!((a.fit, b.fit, fits(1, false, 47_000, 0), fits(1, true, 0, 5_498)), (320, 180, 0, 0));
        drop((a, b));
        assert_eq!(all.load(SeqCst), 0);
    }

    #[test]
    fn jobs_at_the_same_time_never_write_past_the_end() {
        for (objects, lots) in [(0, 0), (0, MOST_LOTS - 4), (MOST_OBJECTS - 1, 0)] {
            let (all, objects, lots) = (AtomicU64::new(0), AtomicUsize::new(objects), AtomicUsize::new(lots));
            std::thread::scope(|s| {
                for job in 0..8_u32 {
                    let (all, objects, lots) = (&all, &objects, &lots);
                    s.spawn(move || {
                        for i in 0..300 {
                            let lot = (i + job) % 3 != 0;
                            let claim = claim(all, if lot { 1 + (i * 37 + job) % 320 } else { 1 }, lot, || (objects.load(SeqCst), lots.load(SeqCst)));
                            if claim.fit != 0 {
                                assert!(objects.fetch_add(claim.fit as usize, SeqCst) + claim.fit as usize <= MOST_OBJECTS);
                                assert!(!lot || lots.fetch_add(1, SeqCst) < MOST_LOTS);
                            }
                        }
                    });
                }
            });
            assert_eq!(all.load(SeqCst), 0);
        }
    }

    /// Where the second place is other code, the first is left alone too.
    #[test]
    fn other_code_is_left_alone() {
        let image = crate::guard::testing::Image::new();
        image.write(ONE.0, &[0x90; 16]);
        image.write(LOT.0, &[0x90; 16]);
        // SAFETY: the test's own image, of which nothing runs.
        assert!(unsafe { place(image.base()) }.is_err());
        assert_eq!((image.read(ONE.0, 16), image.read(LOT.0, 16)), (vec![0x90; 16], vec![0x90; 16]));
    }
}
