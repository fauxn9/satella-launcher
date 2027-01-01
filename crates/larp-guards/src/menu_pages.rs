//! A page of the title's menus that goes on another screen forgets the animation it had on the last (`LARP_MENU_PAGES`).
//!
//! What shows a page (title+0x2a2ecf0, called as one comes in and as one goes out) first asks whether its last animation still plays, to stop it. It keeps
//! that one as a number and the address of its screen's animations. Where the page is on another screen by now, the old one may be gone, and the title ends
//! at the question (`0xc0000005`).
//!
//! Both calls come here first. Where the address kept is not the one of the screen the page is on, both are set to what the title has for no animation (a
//! number of -1, an address of 0), and its function runs as it is.
//!
//! On by default; `LARP_MENU_PAGES=0` (or `off`) leaves the title's code. From Tequila 1.1.0 (`page_transitions.rs`, recompdev), by way of Suspect (DKSus17)
//! from PengVIn (`789ee140`), all GPL-3.0-or-later.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use super::code::Code;
use super::place::{self, DetourError};

/// The function, up to where it has stopped the last animation, and its two calls.
const SHOW: (usize, Code) = (0x2a2_ecf0, Code::new(91, 0xd435_538f_2634_59e4));
const CALLS: [(usize, Code); 2] = [(0x2a2_e99a, Code::new(5, 0x9087_7a18_1561_11bb)), (0x2a2_ebee, Code::new(5, 0x15c7_2a6f_54b5_dd4a))];
/// What the function asks itself: the widget a reference names, or 0, and where a widget's screen has its animations.
const WIDGET: (usize, Code) = (0x2a2_c040, Code::new(17, 0x226e_d036_3e07_1dc7));
const ANIMATIONS_OF: (usize, Code) = (0x1a3_47f0, Code::new(21, 0x1f69_4e84_5af9_dff6));
/// In what shows a page: the last animation's number, the address of its screen's animations, and the reference to the widget that is animated.
const NUMBER: usize = 0x2d8;
const ANIMATIONS: usize = 0x2e0;
const ANIMATED: usize = 0x308;

static TITLE: AtomicUsize = AtomicUsize::new(0);
static FORGOTTEN: AtomicU64 = AtomicU64::new(0);

type Show = unsafe extern "system" fn(usize, usize, u32) -> usize;
type Ask = unsafe extern "system" fn(usize) -> usize;

/// At the function's two calls.
///
/// # Safety
/// Called by the title alone.
unsafe extern "system" fn show(shows: usize, started: usize, name: u32) -> usize {
    let base = TITLE.load(Relaxed);
    // SAFETY: the title's functions, compared before this was placed; the fields are those its own reads next, on this thread.
    unsafe {
        let ask = |at: usize, of: usize| std::mem::transmute::<usize, Ask>(base + at)(of);
        let kept = (shows + ANIMATIONS) as *mut usize;
        if kept.read() != 0 {
            let widget = ask(WIDGET.0, ((shows + ANIMATED) as *const usize).read());
            if widget != 0 && kept.read() != ask(ANIMATIONS_OF.0, widget) {
                ((shows + NUMBER) as *mut u32).write(u32::MAX);
                kept.write(0);
                if let Some(n) = super::guard::worth_a_line(&FORGOTTEN) {
                    tracing::info!("menu pages: one went on another screen and its last animation is forgotten; {n} so far (LARP_MENU_PAGES)");
                }
            }
        }
        std::mem::transmute::<usize, Show>(base + SHOW.0)(shows, started, name)
    }
}

unsafe fn place(base: usize) -> Result<(), DetourError> {
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet. All are compared before one is changed; each of the two holds
    // without the other.
    unsafe {
        for (at, code) in [SHOW, WIDGET, ANIMATIONS_OF].into_iter().chain(CALLS) {
            code.read(base + at).ok_or(DetourError::OtherCode(base + at))?;
        }
        TITLE.store(base, Relaxed);
        for (at, code) in CALLS {
            let call = code.read(base + at).ok_or(DetourError::OtherCode(base + at))?;
            place::call_site(base + at, &call.try_into().expect("a call is five bytes"), show as *const () as usize)?;
        }
    }
    Ok(())
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_MENU_PAGES", "a menu's page on another screen asks nothing of the last one", place);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stands for the title's function: what it is given to ask about.
    extern "system" fn shown(shows: usize, _: usize, _: u32) -> usize {
        // SAFETY: the test's own.
        unsafe { ((shows + ANIMATIONS) as *const usize).read() }
    }

    #[test]
    fn a_page_on_another_screen_asks_nothing_of_the_last_one() {
        let image = crate::guard::testing::Image::new();
        // mov rax, shown; jmp rax
        let mut go = vec![0x48, 0xb8];
        go.extend((shown as *const () as u64).to_le_bytes());
        go.extend([0xff, 0xe0]);
        image.write(SHOW.0, &go);
        // A reference is the address of its widget, a widget's first word its screen, whose animations lie 40h into it.
        image.write(WIDGET.0, &[0x48, 0x89, 0xc8, 0xc3]); // mov rax, rcx; ret
        image.write(ANIMATIONS_OF.0, &[0x48, 0x8b, 0x01, 0x48, 0x83, 0xc0, 0x40, 0xc3]); // mov rax, [rcx]; add rax, 40h; ret
        TITLE.store(image.base(), Relaxed);
        let widget = [0x5000_usize];
        let shows = |number: u32, kept: usize, reference: usize| {
            let mut page = [0usize; ANIMATED / 8 + 1];
            (page[NUMBER / 8], page[ANIMATIONS / 8], page[ANIMATED / 8]) = (number as usize, kept, reference);
            // SAFETY: laid out as the title's, with the test's functions.
            let asked = unsafe { show(page.as_mut_ptr() as usize, 0, 7) };
            (asked, page[NUMBER / 8] as u32)
        };
        let here = widget.as_ptr() as usize;
        assert_eq!(shows(5, 0x4040, here), (0, u32::MAX), "the last screen");
        assert_eq!(shows(5, 0x5040, here), (0x5040, 5), "the same screen");
        assert_eq!(shows(u32::MAX, 0, here), (0, u32::MAX), "no animation yet");
        assert_eq!(shows(5, 0x4040, 0), (0x4040, 5), "no widget: the title leaves before it asks");
    }
}
