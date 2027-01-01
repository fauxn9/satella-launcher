//! Three small changes of the title's own code that need nothing of ours while a picture is made. Each stands in the bytes it replaces or at a call,
//! is compared first, and has a switch; what is not the code known here stays as it is.
//!
//! - **A file that is open has a block of its own** (`LARP_FILE_BLOCKS`). The title has sixteen of them for the files it reads through a buffer, and
//!   stops itself (`int3`) at a seventeenth.
//! - **A worker looks for jobs of the others after it says that it sleeps** (`LARP_SLEEP_MARK`). The title's workers have pools, and those of one help
//!   another. One with nothing to do looks into the pool it helps, says that it sleeps, looks into its own once more and waits. Who gives a pool a job wakes
//!   those alone that say so: a job that came to the other pool between the look and the word woke nobody, and lay there while the worker slept. The word
//!   now comes before both looks.
//! - **An asset that is taken apart does not end the game** (`LARP_ASSET_STOP`). The title stops itself (`int3`) first thing when the last user of one kind
//!   of asset lets go of it, though all that has to be put away then is written right behind the stop. A player's game ended there. It goes on now.
//!
//! From Mandy classic 2.2.6 (`apps/leonida/src/in_place.rs`, GPL-3.0-or-later) by way of Shiraz 4.1, the three that keep the title from ending itself or
//! from a job that nobody takes.

use std::alloc::{Layout, alloc, dealloc};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use super::code::Code;
use super::place;

/// The calls that take a block for a file and give it back, and what they call.
const TAKE_AT: (usize, Code) = (0x15d_bed3, Code::new(5, 0xb48c_5900_0d2c_6a0f));
const GIVE_AT: (usize, Code) = (0x9d_f7c3, Code::new(5, 0x7d5b_0fb0_6dc6_7392));
const TAKES: usize = 0x13_77e0;
const GIVES: usize = 0x4ea_5b80;
/// The bytes of a block: 64 KiB of the file, and what belongs to it.
const BLOCK: usize = 0x1_0030;
/// In front of a block of ours, on the boundary the title's have.
const FRONT: usize = 16;
const OURS: u64 = 0x6b63_6f6c_6245_4c46;

/// Where a worker without a job looks into the pool it helps (`[rdi+30h]`), says that it sleeps (`[rsi+10h]`, 0) and looks into its own (`rdi`).
const SLEEP: (usize, Code) = (0x221_c381, Code::new(51, 0x8eb0_7954_7f26_158c));
/// The same instructions with the word first. What is found in the other pool goes on as what the last look finds: the worker says that it is awake.
const SAYS_IT_FIRST: [u8; 51] = [
    0x31, 0xc0, 0x87, 0x46, 0x10, // xor eax, eax; xchg [rsi+10h], eax
    0x48, 0x8b, 0x4f, 0x30, 0x48, 0x85, 0xc9, 0x74, 0x0e, // mov rcx, [rdi+30h]; test rcx, rcx; je the own pool
    0xe8, 0x5c, 0x16, 0xb8, 0x02, 0x48, 0x85, 0xc0, 0x0f, 0x85, 0x0d, 0x00, 0x00, 0x00, // call the look; test rax, rax; jne found
    0x48, 0x89, 0xf9, 0xe8, 0x4b, 0x16, 0xb8, 0x02, 0x48, 0x85, 0xc0, 0x74, 0x0f, // the own pool: mov rcx, rdi; call; test rax, rax; je the wait
    0x48, 0x89, 0xc3, 0xc7, 0x46, 0x10, 0x01, 0x00, 0x00, 0x00, // found: mov rbx, rax; mov dword [rsi+10h], 1
];
/// What puts away what such an asset holds, whole, and where the stop stands in it: behind the two instructions that open its frame.
const PUTS_AWAY: (usize, Code) = (0x3ed_2610, Code::new(133, 0xbe39_3462_0276_1ad0));
const STOPS: usize = PUTS_AWAY.0 + 5;

/// What both looks call: a job of a pool, or nothing.
#[cfg(test)]
const LOOKS: usize = 0x4d9_d9f0;

static TITLE_TAKES: AtomicUsize = AtomicUsize::new(0);
static TITLE_GIVES: AtomicUsize = AtomicUsize::new(0);

fn block() -> Layout {
    Layout::from_size_align(FRONT + BLOCK, FRONT).expect("a small power of two")
}

/// In place of the title's take, with its arguments: the list, and the bytes of one.
///
/// # Safety
/// Called by the title alone, under its lock.
unsafe extern "system" fn take(list: usize, size: usize) -> *mut u8 {
    // SAFETY: a layout with bytes; the first of them are ours to write.
    let own = if size == BLOCK { unsafe { alloc(block()) } } else { std::ptr::null_mut() };
    if own.is_null() {
        // SAFETY: the title's own, with what it was called with; stored before the call led here.
        let title: unsafe extern "system" fn(usize, usize) -> *mut u8 = unsafe { std::mem::transmute(TITLE_TAKES.load(Relaxed)) };
        // SAFETY: as above.
        return unsafe { title(list, size) };
    }
    // SAFETY: inside the allocation.
    unsafe {
        own.cast::<u64>().write(OURS);
        own.add(FRONT)
    }
}

/// In place of the title's giving back, with its arguments: the list and the block.
///
/// # Safety
/// As [`take`]; `given` is one that gave.
unsafe extern "system" fn give(list: usize, given: *mut u8) {
    // SAFETY: ours have this in front; the title's lie in one piece of memory of its own, with its own numbers before each.
    unsafe {
        let own = given.sub(FRONT);
        if own.cast::<u64>().read() == OURS {
            own.cast::<u64>().write(0);
            return dealloc(own, block());
        }
        let title: unsafe extern "system" fn(usize, *mut u8) = std::mem::transmute(TITLE_GIVES.load(Relaxed));
        title(list, given);
    }
}

/// Whether all of `around` is there.
///
/// # Safety
/// `base` is where the program of [`super::BUILD`] is mapped.
unsafe fn there(base: usize, around: &[(usize, Code)]) -> Result<(), String> {
    // SAFETY: by the contract.
    match around.iter().find(|(at, code)| unsafe { code.read(base + at) }.is_none()) {
        Some((at, _)) => Err(format!("title+{at:#x} is not the code known here")),
        None => Ok(()),
    }
}

/// # Safety
/// As [`there`], and none of the program's code runs yet. The same for those below.
unsafe fn own_blocks(base: usize) -> Result<String, String> {
    // SAFETY: by the contract; calls of functions with these arguments, and what stands in for them does what they do.
    unsafe {
        there(base, &[TAKE_AT, GIVE_AT])?;
        TITLE_TAKES.store(base + TAKES, Relaxed);
        TITLE_GIVES.store(base + GIVES, Relaxed);
        // The giving back first: alone it does as the title does.
        for (at, code, hook) in [(GIVE_AT.0, GIVE_AT.1, give as *const () as usize), (TAKE_AT.0, TAKE_AT.1, take as *const () as usize)] {
            let call: [u8; 5] = code.read(base + at).and_then(|c| c.try_into().ok()).ok_or("the call is gone")?;
            place::call_site(base + at, &call, hook).map_err(|e| e.to_string())?;
        }
    }
    Ok("each file that is open has a block of its own".into())
}

unsafe fn sleep_mark(base: usize) -> Result<String, String> {
    // SAFETY: by the contract; whole instructions, entered at the first alone.
    unsafe { place::patch(base + SLEEP.0, &SLEEP.1, &SAYS_IT_FIRST) }.map_err(|e| e.to_string())?;
    Ok("a worker says that it sleeps before it looks for the others' jobs".into())
}

unsafe fn asset_stop(base: usize) -> Result<String, String> {
    // SAFETY: by the contract; one whole instruction of one byte becomes another.
    unsafe {
        there(base, &[PUTS_AWAY])?;
        place::patch(base + STOPS, &[0xcc_u8][..], &[0x90]).map_err(|e| e.to_string())?;
    }
    Ok("an asset is put away without a stop".into())
}

type Change = unsafe fn(usize) -> Result<String, String>;
const CHANGES: [(&str, Change); 3] = [
    ("LARP_FILE_BLOCKS", own_blocks),
    ("LARP_SLEEP_MARK", sleep_mark),
    ("LARP_ASSET_STOP", asset_stop),
];

/// Makes the three in the image at `base`, if it is the build they are for, but for those switched off. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    if blake3_hex != super::BUILD {
        return;
    }
    for (switch, change) in CHANGES {
        if !super::switch::on_by_default(switch) {
            tracing::info!("in place: left as the title has it ({switch})");
            continue;
        }
        // SAFETY: this exact image (its hash), mapped at `base`; no title code runs yet.
        match unsafe { change(base) } {
            Ok(done) => tracing::info!("in place: {done} ({switch})"),
            Err(why) => tracing::warn!("in place: {switch}: {why}; it stays as it is"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_whole_and_goes_back_where_it_came_from() {
        static GIVEN: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "system" fn title_gives(_: usize, given: *mut u8) {
            GIVEN.store(given as usize, Relaxed);
        }
        TITLE_GIVES.store(title_gives as *const () as usize, Relaxed);
        // SAFETY: blocks of ours, and one that is not.
        unsafe {
            let blocks: Vec<_> = (0..40).map(|_| take(1, BLOCK)).collect();
            for &b in &blocks {
                assert_eq!(b as usize % 16, 0);
                b.write_bytes(0x33, BLOCK);
            }
            blocks.into_iter().for_each(|b| give(1, b));
            assert_eq!(GIVEN.load(Relaxed), 0);
            let mut title = [0u64; 8];
            let theirs = title.as_mut_ptr().add(2).cast::<u8>();
            give(1, theirs);
            assert_eq!(GIVEN.load(Relaxed), theirs as usize);
        }
    }

    /// Both looks still call the same, and what the first finds goes where what the second finds goes.
    #[test]
    fn the_word_comes_before_both_looks() {
        let to = |end: usize| (SLEEP.0 + end).wrapping_add_signed(i32::from_le_bytes(SAYS_IT_FIRST[end - 4..end].try_into().unwrap()) as isize);
        assert_eq!((SLEEP.1.length(), to(19), to(36)), (SAYS_IT_FIRST.len(), LOOKS, LOOKS));
        assert_eq!((to(28), 14 + usize::from(SAYS_IT_FIRST[13])), (SLEEP.0 + 41, 28), "found; the own pool");
        // (Nothing found: past the mark and five bytes more, to the wait, as before.)
        assert_eq!(41 + usize::from(SAYS_IT_FIRST[40]), SAYS_IT_FIRST.len() + 5);
    }
}
