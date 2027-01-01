//! What the wheels of a vehicle touch is let go of once (`LARP_VEH_CONTACTS`).
//!
//! It is kept in an object of its own, whose address stands with the vehicle's wheels. The title's function that lets go of it reads the address, ends the
//! object, and only then clears the address. It is called from the work of the vehicle's physics and from whatever makes a vehicle stand still, on two
//! threads and under no common lock: where both have read the address, the second gives back memory nobody has any more, and the title ends at the `int3`
//! of its own release (title+0x3bf4, `0x80000003`).
//!
//! Here the address is taken and cleared in one step before the title's function runs: one of the two ends the object, and the other finds none.
//!
//! On by default; `LARP_VEH_CONTACTS=0` (or `off`) leaves the title's code. From Tequila 1.1.0 (`vehcontacts.rs`, recompdev, GPL-3.0-or-later).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::code::Code;
use super::place::{self, DetourError};

/// The function, and the three pushes and the frame it begins with; behind them, where the address is and that it is cleared last.
const LET_GO: (usize, Code) = (0x518_d310, Code::new(7, 0xe38b_79e4_3fe6_f432));
const WHOLE: Code = Code::new(30, 0xda3c_33ef_9253_ad7b);
/// Where the address stands with the wheels.
const CONTACTS: usize = 0xc0;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// The wheels that are seen to, each at a place by its address.
static BUSY: [AtomicUsize; 64] = [const { AtomicUsize::new(0) }; 64];
static MET: AtomicU64 = AtomicU64::new(0);

type LetGo = unsafe extern "system" fn(usize);
type End = unsafe extern "system" fn(usize, u32) -> usize;

/// In place of the title's.
///
/// # Safety
/// Called by the title alone: `wheels` are a vehicle's.
unsafe extern "system" fn let_go(wheels: usize) {
    let busy = &BUSY[(wheels >> 4) % BUSY.len()];
    if busy.swap(wheels, Ordering::AcqRel) == wheels
        && let Some(n) = super::guard::worth_a_line(&MET)
    {
        tracing::info!("vehicle contacts: two threads let go of one vehicle's at a time; {n} so far (LARP_VEH_CONTACTS)");
    }
    // SAFETY: the title's own call: the address stands there, aligned, for as long as the call lasts; an object has what ends it second in its table,
    // and the function as it was takes the same.
    unsafe {
        let object = (*((wheels + CONTACTS) as *const AtomicUsize)).swap(0, Ordering::AcqRel);
        if object != 0 {
            let end: End = std::mem::transmute(*((*(object as *const usize) + 8) as *const usize));
            end(object, 1);
        }
        std::mem::transmute::<usize, LetGo>(ORIGINAL.load(Ordering::Acquire))(wheels);
    }
    let _ = busy.compare_exchange(wheels, 0, Ordering::AcqRel, Ordering::Relaxed);
}

unsafe fn place(base: usize) -> Result<(), DetourError> {
    let at = base + LET_GO.0;
    // SAFETY: the build the place is for, mapped at `base`, of which nothing runs yet; the hook takes what the function takes.
    unsafe {
        if WHOLE.read(at).is_none() {
            return Err(DetourError::OtherCode(at));
        }
        place::detour(at, &LET_GO.1, &[], let_go as *const () as usize, &ORIGINAL)
    }
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_VEH_CONTACTS", "what a vehicle's wheels touch is let go of once", place);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_two_threads_one_ends_the_object() {
        static ENDED: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "system" fn end(_: usize, _: u32) -> usize {
            ENDED.fetch_add(1, Ordering::Relaxed)
        }
        unsafe extern "system" fn nothing(_: usize) {}
        // (What the guard keeps is one for all tests: none that places it runs meanwhile.)
        let _alone = crate::guard::testing::Image::new();
        ORIGINAL.store(nothing as *const () as usize, Ordering::Release);
        let table = [0, end as *const () as usize];
        let object = [table.as_ptr() as usize];
        let wheels: [AtomicUsize; 0x20] = std::array::from_fn(|_| AtomicUsize::new(0));
        let (at, gate) = (wheels.as_ptr() as usize, std::sync::Barrier::new(3));
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    for _ in 0..1000 {
                        gate.wait();
                        // SAFETY: laid out as a vehicle's, with a table of the test's own.
                        unsafe { let_go(at) };
                        gate.wait();
                    }
                });
            }
            for n in 1..=1000 {
                wheels[CONTACTS / 8].store(object.as_ptr() as usize, Ordering::Release);
                gate.wait();
                gate.wait();
                assert_eq!((ENDED.load(Ordering::Relaxed), wheels[CONTACTS / 8].load(Ordering::Acquire)), (n, 0));
            }
        });
    }
}
