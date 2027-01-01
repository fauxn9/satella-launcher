//! Putting a fix in its place: the program's own loader does it (`crate::loader`), which writes nothing where the bytes are not the ones it is
//! given. Here what is expected may be [`Code`](super::code::Code), known by its sum: the bytes are read where they are once they are known.

use super::code::Expected;
use larp_loader as loader;
pub use loader::DetourError;
pub use loader::callhook::{Regs, redirect_call};

type Placed = Result<(), DetourError>;

/// What is at `target`, if it is what is expected.
///
/// # Safety
/// As many bytes can be read there.
unsafe fn known(target: usize, expected: &(impl Expected + ?Sized)) -> Result<Vec<u8>, DetourError> {
    // SAFETY: this function's contract.
    unsafe { expected.read(target) }.ok_or(DetourError::OtherCode(target))
}

/// The loader's `detour`.
///
/// # Safety
/// As the loader's.
pub unsafe fn detour(target: usize, displaced: &(impl Expected + ?Sized), rip_relative: &[usize], hook: usize, original: &std::sync::atomic::AtomicUsize) -> Placed {
    // SAFETY: this function's contract.
    unsafe { loader::detour(target, &known(target, displaced)?, rip_relative, hook, original) }
}

/// The loader's `replace`.
///
/// # Safety
/// As the loader's.
pub unsafe fn replace(target: usize, entry: &(impl Expected + ?Sized), hook: usize) -> Placed {
    // SAFETY: this function's contract.
    unsafe { loader::replace(target, &known(target, entry)?, hook) }
}

/// The loader's `call_stub`.
///
/// # Safety
/// As the loader's.
pub unsafe fn call_stub(target: usize, old: &(impl Expected + ?Sized), stub: &[u8]) -> Placed {
    // SAFETY: this function's contract.
    unsafe { loader::call_stub(target, &known(target, old)?, stub) }
}

/// The loader's `call_site`.
///
/// # Safety
/// As the loader's.
pub unsafe fn call_site(target: usize, old: &[u8; 5], hook: usize) -> Placed {
    // SAFETY: this function's contract.
    unsafe { loader::call_site(target, old, hook) }
}

/// The loader's `patch`.
///
/// # Safety
/// As the loader's.
pub unsafe fn patch(target: usize, old: &(impl Expected + ?Sized), new: &[u8]) -> Placed {
    // SAFETY: this function's contract.
    unsafe { loader::patch(target, &known(target, old)?, new) }
}

/// Aims the direct jump (`E9`) at `target` at `hook`, which goes on in the game's code with every register and the stack as they were.
///
/// # Safety
/// As the loader's `replace`, of a jump.
pub unsafe fn jump_site(target: usize, old: &[u8; 5], hook: usize) -> Placed {
    if old[0] != 0xE9 {
        return Err(DetourError::OtherCode(target));
    }
    // SAFETY: this function's contract; what is written over the jump is one, too.
    unsafe { replace(target, old, hook) }
}

/// The stub for [`call_stub`] that goes on into `code`: a jump by the address behind it.
pub fn jump_to(code: usize) -> [u8; 14] {
    let mut stub = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    stub[6..].copy_from_slice(&code.to_le_bytes());
    stub
}
