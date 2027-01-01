//! The guards placed in the program itself, where a path to it is given: `LARP_GUARDS_IMAGE`. It is read, mapped in memory of the test's own, and none of
//! its code runs.

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};

/// The sections of the program in `file` where it has them, at an address of Windows' choice; the address and the size.
fn mapped(file: &[u8]) -> (usize, usize) {
    let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
    let half = |at: usize| u16::from_le_bytes(file[at..at + 2].try_into().unwrap()) as usize;
    let pe = word(60);
    let (sections, first, size) = (half(pe + 6), pe + 24 + half(pe + 20), word(pe + 24 + 56));
    // SAFETY: memory of the test's own, kept until it ends; each section's bytes are in the file and in the image.
    unsafe {
        let base = VirtualAlloc(std::ptr::null(), size, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE) as *mut u8;
        assert!(!base.is_null(), "{size:#x} bytes");
        for i in 0..sections {
            let at = first + 40 * i;
            let (va, raw, from) = (word(at + 12), word(at + 16).min(word(at + 8).max(1)), word(at + 20));
            std::ptr::copy_nonoverlapping(file[from..from + raw].as_ptr(), base.add(va), raw);
        }
        (base as usize, size)
    }
}

/// Every guard finds its places, and changes what it says it changes and nothing else.
#[test]
#[ignore = "needs the program: LARP_GUARDS_IMAGE"]
fn each_guard_finds_its_places_in_the_program() {
    let Some(path) = std::env::var_os("LARP_GUARDS_IMAGE") else { return };
    // (What the guards keep is one for all tests: those that use it have such an image, and one test has one at a time.)
    let _alone = super::guard::testing::Image::new();
    let file = std::fs::read(path).unwrap();
    let (base, size) = mapped(&file);
    // SAFETY: the image above.
    let now = || unsafe { std::slice::from_raw_parts(base as *const u8, size) };
    // The pages of code alone: what the guards change is there.
    let mut before = now()[..0x6A0_0000].to_vec();
    for (name, install) in super::MENDS.into_iter().chain(super::GUARDS).filter(|(name, _)| *name != "notices") {
        install(super::BUILD, base);
        let mut changed: Vec<(usize, usize)> = Vec::new();
        for (page, (was, is)) in before.chunks(4096).zip(now()[..before.len()].chunks(4096)).enumerate() {
            if was == is {
                continue;
            }
            for i in (0..was.len()).filter(|&i| was[i] != is[i]) {
                let at = page * 4096 + i;
                match changed.last_mut() {
                    Some((_, to)) if at <= *to + 8 => *to = at + 1,
                    _ => changed.push((at, at + 1)),
                }
            }
        }
        let code = before.len();
        before.copy_from_slice(&now()[..code]);
        println!("{name}: {}", changed.iter().map(|(from, to)| format!("{from:#x}+{}", to - from)).collect::<Vec<_>>().join(", "));
        // (These two change nothing before a fault.)
        assert!(!changed.is_empty() || matches!(name, "known_faults" | "script_fields"), "{name} found no place");
    }
}
