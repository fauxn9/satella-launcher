//! The brightness of a picture is measured step by step (`LARP_EXPOSURE_WAIT`).
//!
//! The title measures it with three programs of the card in a row: two buffers are emptied, the picture is counted into them, and the mean is worked out of
//! them. It asks for the buffers to be written to once, before the first, and for nothing after it: the card may count while it still empties, and take the
//! mean while it still counts. Between two such programs elsewhere the title asks again, which it turns into a wait for what was written. It now asks again
//! here, too, with its own function and for those two buffers alone.
//!
//! On by default; `LARP_EXPOSURE_WAIT=0` (or `off`) leaves the title's code. From EngineHook (`title_fixes/exposure.rs`, `2070540`, SavageCore), which has
//! the find from Shiraz (both GPL-3.0-or-later).

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use super::code::Code;
use super::place::{self, DetourError};

/// The dispatches of the count and of the mean, both calls of [`DISPATCH`].
const CALLS: [(usize, Code); 2] = [(0x146_9e88, Code::new(5, 0xaa9a_be4b_acf7_292d)), (0x146_a53f, Code::new(5, 0x5a55_0770_a7a6_b867))];
/// How the title asks, before the first: what is done here is what is done there.
const ASKED: (usize, Code) = (0x146_9432, Code::new(44, 0x6d2e_c373_fd1f_00b6));
/// `void(context, x, y, z)`.
const DISPATCH: usize = 0x5_6a20;
/// `void(context, u8 now, resource, &part, u16 state)`.
const ASK: usize = 0x4db_ce00;
/// The addresses of the views of the two buffers.
const VIEWS: [usize; 2] = [0x876_7558, 0x876_7568];
/// How many resources the title keeps the state of.
const FOLLOWED: usize = 0xa94_3ab8;
/// Written to by a program of the card, all parts of it.
const WRITTEN: u16 = 0x105;
/// The mark in a context that the title sets before it asks.
const MARK: usize = 0x1_21a4;

/// The title's image.
static BASE: AtomicUsize = AtomicUsize::new(0);

/// The part of a resource a view is of.
#[repr(C)]
struct Part {
    first: u32,
    planes: u16,
}

/// In place of the title's two calls.
extern "system" fn dispatch(context: usize, x: u32, y: u32, z: u32) {
    let base = BASE.load(Relaxed);
    // SAFETY: the title's own functions and globals in the image this was placed in, on the thread that writes `context`; what is looked at before each
    // question is what the title looks at.
    unsafe {
        let ask: extern "system" fn(usize, u8, usize, *const Part, u16) = std::mem::transmute(base + ASK);
        let followed = ((base + FOLLOWED) as *const u16).read();
        for view in VIEWS {
            let view = ((base + view) as *const usize).read();
            if view == 0 {
                continue;
            }
            let resource = ((view + 8) as *const usize).read();
            if resource == 0 || ((resource + 0x12) as *const u16).read().wrapping_sub(1) >= followed {
                continue;
            }
            let part = Part { first: ((view + 0x12) as *const u32).read_unaligned(), planes: ((view + 0x16) as *const u16).read() };
            ((context + MARK) as *mut u8).write(1);
            ask(context, 1, resource, &part, WRITTEN);
        }
        let dispatch: extern "system" fn(usize, u32, u32, u32) = std::mem::transmute(base + DISPATCH);
        dispatch(context, x, y, z);
    }
}

unsafe fn place(base: usize) -> Result<(), DetourError> {
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet. All are compared before one is changed.
    unsafe {
        ASKED.1.read(base + ASKED.0).ok_or(DetourError::OtherCode(base + ASKED.0))?;
        let mut were = [[0u8; 5]; 2];
        for (was, (at, code)) in were.iter_mut().zip(CALLS) {
            *was = code.read(base + at).ok_or(DetourError::OtherCode(base + at))?.try_into().expect("a call is five bytes");
        }
        BASE.store(base, Relaxed);
        for (was, (at, _)) in were.iter().zip(CALLS) {
            place::call_site(base + at, was, dispatch as *const () as usize)?;
        }
    }
    Ok(())
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_EXPOSURE_WAIT", "the brightness of a picture is measured step by step", place);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static DONE: RefCell<Vec<(usize, u32, u32, u32)>> = const { RefCell::new(Vec::new()) };
    }

    extern "system" fn asked(context: usize, now: u8, resource: usize, part: *const Part, state: u16) {
        // SAFETY: the test's own.
        let (mark, part) = unsafe { (((context + MARK) as *mut u8).replace(0), &*part) };
        assert_eq!((mark, now, state), (1, 1, WRITTEN));
        DONE.with_borrow_mut(|done| done.push((resource, part.first, u32::from(part.planes), 0)));
    }

    extern "system" fn dispatched(_: usize, x: u32, y: u32, z: u32) {
        DONE.with_borrow_mut(|done| done.push((0, x, y, z)));
    }

    #[test]
    fn both_buffers_are_asked_for_before_the_program_runs() {
        let image = crate::guard::testing::Image::new();
        let jump = |to: *const ()| [&[0xFF, 0x25, 0, 0, 0, 0][..], &(to as u64).to_le_bytes()].concat();
        image.write(ASK, &jump(asked as *const ()));
        image.write(DISPATCH, &jump(dispatched as *const ()));
        image.write(FOLLOWED, &9_u16.to_le_bytes());
        // Two buffers: number 9, the last that is followed, and number 0, which is not.
        let resources = [[0_u16, 0, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0], [0; 12]];
        let views = resources.each_ref().map(|resource| {
            let mut view = [0_u8; 24];
            view[8..16].copy_from_slice(&(resource.as_ptr() as u64).to_le_bytes());
            view[0x12..0x18].copy_from_slice(&[4, 3, 2, 1, 6, 5]);
            view
        });
        let views = views.each_ref().map(|view| {
            // (On a boundary of eight, as the title's.)
            let mut at = vec![0_u64; 3];
            // SAFETY: as many bytes of both.
            unsafe { std::ptr::copy_nonoverlapping(view.as_ptr(), at.as_mut_ptr().cast(), 24) };
            at
        });
        for (at, view) in VIEWS.into_iter().zip(&views) {
            image.write(at, &(view.as_ptr() as u64).to_le_bytes());
        }
        BASE.store(image.base(), Relaxed);
        let context = vec![0_u8; MARK + 8];
        dispatch(context.as_ptr() as usize, 60, 34, 1);
        assert_eq!(DONE.take(), [(resources[0].as_ptr() as usize, 0x0102_0304, 0x0506, 0), (0, 60, 34, 1)]);
    }
}
