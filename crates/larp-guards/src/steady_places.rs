//! A place the title's scripts name again and again, but not for every picture, stays named in between (`LARP_STEADY_PLACES`).
//!
//! The title loads the world around a few places: where the camera is, and those its scripts name, each of which counts for the one picture it was named for.
//! One script names its place, some 300 m from the player, every 0.4 s: thirteen to eighteen cars there went to their finest shape and back each time, 45 to
//! 60 MiB read and given up again, and with that beat a picture came late.
//!
//! Here a place that comes back within a second is named in the pictures its script leaves out, until a second after the script named it last. A place named
//! once, one named for every picture and one that moves are as before, and two of the title's six places always stay free for its own cameras.
//!
//! On by default; `LARP_STEADY_PLACES=0` (or `off`) leaves the title's code. From Tequila 1.1.0 (`steady_areas.rs`, recompdev, GPL-3.0-or-later).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::code::Code;
use super::place::{self, DetourError};

/// Takes what the scripts named into the title's table, once for each picture, without arguments; and names a place: where (four numbers) and for what.
const TAKE: (usize, Code) = (0x275_ffe0, Code::new(9, 0x1c97_55a5_486c_b5d3));
const NAME: (usize, Code) = (0x276_0050, Code::new(8, 0x7202_106c_e8e1_f0ff));
/// How many places the table has, of six; how many the scripts named since it was last taken, and the first of these, each so long.
const HELD: usize = 0xab5_6fa4;
const NAMED: usize = 0xab5_9dd4;
const FIRST: usize = 0xab5_9de0;
const STEP: usize = 0x7b0;
const ROOM: u32 = 6;
const SPARE: u32 = 2;

const HOLD: Duration = Duration::from_secs(1);
/// Places remembered at the most: one that moves is a new one each time.
const MOST: usize = 256;
/// Nearer than this along each axis, in metres, is the same place.
const SAME: f32 = 0.1;

static TITLE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static PLACES: Mutex<Places> = Mutex::new(Places(Vec::new()));
static KEPT: AtomicU64 = AtomicU64::new(0);

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Where([f32; 4]);

struct Known {
    at: Where,
    what: u32,
    last: Instant,
    /// Not named for the picture before this one.
    missed: bool,
    /// It was left out and came back: kept from then on.
    returns: bool,
}

impl Known {
    fn is(&self, at: &Where, what: u32) -> bool {
        self.what == what && self.at.0[..3].iter().zip(&at.0[..3]).all(|(a, b)| (a - b).abs() < SAME)
    }
}

struct Places(Vec<Known>);

impl Places {
    /// One picture: what the scripts named for it, and what is to be named besides.
    fn picture(&mut self, named: &[(Where, u32)], now: Instant) -> Vec<(Where, u32)> {
        self.0.retain(|known| now.saturating_duration_since(known.last) <= HOLD);
        for known in &mut self.0 {
            let Some((at, _)) = named.iter().find(|(at, what)| known.is(at, *what)) else {
                known.missed = true;
                continue;
            };
            known.returns |= known.missed;
            (known.at, known.last, known.missed) = (*at, now, false);
        }
        for &(at, what) in named {
            if !self.0.iter().any(|known| known.is(&at, what)) {
                if self.0.len() == MOST
                    && let Some(oldest) = (0..MOST).min_by_key(|&i| (self.0[i].returns, self.0[i].last))
                {
                    self.0.swap_remove(oldest);
                }
                self.0.push(Known { at, what, last: now, missed: false, returns: false });
            }
        }
        self.0.iter().filter(|known| known.returns && known.missed).map(|known| (known.at, known.what)).collect()
    }
}

/// In place of what takes the places named.
extern "system" fn take() {
    let base = TITLE.load(Ordering::Relaxed);
    // SAFETY: the title's own numbers, read on the thread and at the moment it reads them itself, and no more of them than it has room for.
    let named: Vec<(Where, u32)> = unsafe {
        let many = ((base + NAMED) as *const u32).read_volatile().min(ROOM) as usize;
        (0..many).map(|i| base + FIRST + i * STEP).map(|at| ((at as *const Where).read_unaligned(), ((at + 16) as *const u32).read_unaligned())).collect()
    };
    // SAFETY: the function as it was, stored before this could be reached.
    unsafe { std::mem::transmute::<usize, extern "system" fn()>(ORIGINAL.load(Ordering::Acquire))() };
    let kept = PLACES.lock().unwrap_or_else(PoisonError::into_inner).picture(&named, Instant::now());
    for (at, what) in kept {
        // SAFETY: as above; the function takes these, and the table has room.
        unsafe {
            if ((base + HELD) as *const u32).read_volatile() >= ROOM - SPARE {
                break;
            }
            std::mem::transmute::<usize, extern "system" fn(*const Where, u32)>(base + NAME.0)(&at, what);
        }
        if let Some(n) = super::guard::worth_a_line(&KEPT) {
            tracing::debug!("steady places: one a script names now and then was named in between; {n} so far (LARP_STEADY_PLACES)");
        }
    }
}

unsafe fn place(base: usize) -> Result<(), DetourError> {
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet; the function has no arguments.
    unsafe {
        NAME.1.read(base + NAME.0).ok_or(DetourError::OtherCode(base + NAME.0))?;
        TITLE.store(base, Ordering::Relaxed);
        place::detour(base + TAKE.0, &TAKE.1, &[], take as *const () as usize, &ORIGINAL)
    }
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_STEADY_PLACES", "a place the scripts name now and then stays named in between", place);
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAR: (Where, u32) = (Where([-1151.5, 394.7, -2.3, 0.0]), 0);

    /// The pictures of `count`, 25 ms apart, in which something is named besides what `named` says.
    fn besides(places: &mut Places, count: u32, named: impl Fn(u32) -> Option<(Where, u32)>) -> Vec<u32> {
        let start = Instant::now();
        (0..count).filter(|&i| !places.picture(named(i).as_slice(), start + Duration::from_millis(25) * i).is_empty()).collect()
    }

    #[test]
    fn a_place_named_for_every_sixteenth_picture_is_there_for_all() {
        // (That it comes back is known from the second time on.)
        let kept = besides(&mut Places(Vec::new()), 100, |i| (i % 16 == 0).then_some(FAR));
        assert_eq!(kept, (17..100).filter(|i| i % 16 != 0).collect::<Vec<_>>());
    }

    #[test]
    fn it_is_let_go_a_second_after_the_last_time() {
        let mut places = Places(Vec::new());
        assert_eq!(besides(&mut places, 200, |i| (i == 0 || i == 16).then_some(FAR)), (17..=56).collect::<Vec<_>>());
        assert!(places.0.is_empty());
    }

    #[test]
    fn a_place_named_once_or_always_or_too_seldom_or_for_something_else_is_as_before() {
        let none = |named: &dyn Fn(u32) -> Option<(Where, u32)>| besides(&mut Places(Vec::new()), 400, named).is_empty();
        assert!(none(&|i| (i == 3).then_some(FAR)) && none(&|_| Some(FAR)) && none(&|i| (i % 50 == 0).then_some(FAR)));
        assert!(none(&|i| (i % 16 == 0).then_some((FAR.0, i / 16))));
    }

    #[test]
    fn a_place_that_moves_is_as_before_and_takes_no_more_than_its_room() {
        let (mut places, start) = (Places(Vec::new()), Instant::now());
        for i in 0..5000 {
            assert!(places.picture(&[(Where([i as f32, 0.0, 0.0, 0.0]), 1)], start + Duration::from_millis(1) * i).is_empty());
            assert!(places.0.len() <= MOST);
        }
    }
}
