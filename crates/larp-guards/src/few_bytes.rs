//! Five faults of the title that a few bytes of its own code mend. What stands at every place of a fix is compared before one is changed, and what comes
//! there is as long as what was there.
//!
//! Two are guards:
//!
//! - **The parts of an object are counted once they are there** (`LARP_PART_LIST`). An object that is put in its place takes over a list of parts. The title
//!   writes how many there are, then asks for their memory, and last says where that is: another thread that reads the list meanwhile goes by a number
//!   without a place, and the game ends there. The number comes last now.
//! - **A change of settings** (`LARP_SETTINGS_GUARD`). The title makes its shadows' effect anew then, but a part of it keeps the one from before, which is
//!   gone, and draws with that; it takes the one there is. And at the end of a picture the title looks twice whether its memory is to be made anew, the
//!   second time when it has let the next picture begin: what was asked for in between waits for the end of that one.
//!
//! Three mend what is seen, or counted:
//!
//! - **Glass after the water** (`LARP_WATER_GLASS`). A pane drawn after the water was given no picture of what is behind it, and was black. It is given the
//!   one that all else after the water gets.
//! - **The milliseconds of a picture** (`LARP_FRAME_MILLISECONDS`). The title's clock keeps what is left over of a millisecond for the next picture; what it
//!   tells its countdowns leaves it out, and they run late: by a hundredth at 30 pictures a second, by a seventh at 144. They are told what the clock is.
//! - **The grid of light probes** (`LARP_PROBE_GRID`). "Ultra" makes it finer by a number that nobody puts back when the setting is lowered: the probes stayed
//!   as many as with it until the next start. The number is the one of the start again.
//!
//! On by default; `=0` (or `off`) leaves the title's code. From EngineHook (SavageCore, `sites/title-fixes.toml`, `2070540`, GPL-3.0-or-later), which found
//! the list, the second look and the milliseconds (after Mandy) itself, has the effect and the probes from Darner by way of Visix, and the glass from Coroq
//! and Victory Fidelity by way of Visix (all GPL-3.0-or-later). Each was read again in the title's code before it was taken.

use super::code::Code;
use super::place::{self, DetourError};

struct Fix {
    switch: &'static str,
    what: &'static str,
    /// Code the fix goes by and leaves as it is.
    beside: &'static [(usize, Code)],
    /// Where, what stands there, and what comes there.
    places: &'static [(usize, Code, &'static [u8])],
}

pub const PART_LIST: usize = 0;
pub const SETTINGS: usize = 1;
pub const GLASS: usize = 2;
pub const MILLISECONDS: usize = 3;
pub const PROBES: usize = 4;

const FIXES: [Fix; 5] = [
    Fix {
        switch: "LARP_PART_LIST",
        what: "the parts of an object are counted once they are there",
        beside: &[],
        places: &[
            (
                0x545_9282,
                Code::new(28, 0x5592_03e4_0fc5_e17b),
                &[
                    0xC1, 0xE0, 0x10, // shl eax, 16
                    0x89, 0x43, 0x08, // mov [rbx+8], eax: none of them yet, and room for all
                    0x0F, 0x84, 0x93, 0x01, 0x00, 0x00, // jz: there are none
                    0xB9, 0x08, 0x00, 0x00, 0x00, // mov ecx, 8
                    0xC1, 0xE8, 0x0B, // shr eax, 11: 32 times their number
                    0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            // movzx ecx, word ptr [rdi+8]: the other list's number
            (0x545_92cc, Code::new(7, 0xa7ef_b540_3668_c30c), &[0x0F, 0xB7, 0x4F, 0x08, 0x66, 0x85, 0xC9]),
            (
                0x545_933e,
                Code::new(30, 0xa188_1c7b_adf0_f4df),
                &[
                    0x4C, 0x8B, 0x54, 0x10, 0x78, // mov r10, [rax+rdx+78h]: in one what took three
                    0x4C, 0x89, 0x54, 0x16, 0x78, // mov [rsi+rdx+78h], r10
                    0xEB, 0x12, // jmp behind this
                    0x75, 0xA5, // jnz: the next part
                    0x0F, 0xB7, 0x4F, 0x08, // movzx ecx, word ptr [rdi+8]
                    0x66, 0x89, 0x4B, 0x08, // mov [rbx+8], cx: all of them are there
                    0xE9, 0xB1, 0x00, 0x00, 0x00, // jmp to the end
                    0x0F, 0x1F, 0x00,
                ],
            ),
            // jmp to that jnz, with the title's comparison
            (0x545_9404, Code::new(6, 0x5355_6418_0d0a_02fa), &[0xE9, 0x41, 0xFF, 0xFF, 0xFF, 0x90]),
        ],
    },
    Fix {
        switch: "LARP_SETTINGS_GUARD",
        what: "a change of settings waits for the end of a picture, and the shadows take the effect there is",
        beside: &[
            // Where the part of the shadows gets the effect it keeps, and the question whether all is to be made anew.
            (0x7b_50d3, Code::new(14, 0xa21b_871d_2b1c_6ce7)),
            (0x247_3680, Code::new(7, 0x8ed9_b81a_312b_0929)),
        ],
        places: &[
            // mov rcx, [title+84dca20h]
            (0x53_748c, Code::new(7, 0x257b_ad7a_265a_3d21), &[0x48, 0x8B, 0x0D, 0x8D, 0x55, 0xFA, 0x07]),
            (
                0x23c_f554,
                Code::new(20, 0x9d9d_3c0d_5b0e_f82b),
                &[
                    0x84, 0xDB, // test bl, bl: the first look
                    0x74, 0x3B, // jz to the end: the next picture has begun
                    0x8A, 0x05, 0xC2, 0xEE, 0x20, 0x05, // mov al, [title+75de420h]
                    0x66, 0x2E, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
        ],
    },
    Fix {
        switch: "LARP_WATER_GLASS",
        what: "glass drawn after the water shows what is behind it",
        beside: &[(0x20_5060, Code::new(3, 0x3999_141a_e76c_3ddd))],
        places: &[(
            0x20_5046,
            Code::new(8, 0x16df_91f0_4aa2_d1c7),
            &[
                0x8D, 0x46, 0xF5, // lea eax, [rsi-0Bh]
                0x24, 0xDF, // and al, 0DFh: none for the two kinds of glass
                0x40, 0x08, 0xF8, // or al, dil: and not after the water
            ],
        )],
    },
    Fix {
        switch: "LARP_FRAME_MILLISECONDS",
        what: "the title's countdowns are told the milliseconds its clock is",
        beside: &[],
        // mov [rcx+10h], eax
        places: &[(0x222_60f7, Code::new(7, 0x77d5_6116_5792_c7c0), &[0x89, 0x41, 0x10, 0xC5, 0xF2, 0x5E, 0xC0])],
    },
    Fix {
        switch: "LARP_PROBE_GRID",
        what: "the grid of light probes is the one of its setting",
        beside: &[],
        // mov r15d, 32
        places: &[(0x1ee_803f, Code::new(7, 0x20fb_de83_0374_de43), &[0x41, 0xBF, 0x20, 0x00, 0x00, 0x00, 0x90])],
    },
];

unsafe fn place<const N: usize>(base: usize) -> Result<(), DetourError> {
    let fix = &FIXES[N];
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet. Whole instructions, compared before one is changed.
    unsafe {
        for (at, code) in fix.beside.iter().copied().chain(fix.places.iter().map(|&(at, code, _)| (at, code))) {
            code.read(base + at).ok_or(DetourError::OtherCode(base + at))?;
        }
        for (at, code, ours) in fix.places {
            place::patch(base + at, code, ours)?;
        }
    }
    Ok(())
}

/// Puts the fix `N` in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install<const N: usize>(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, FIXES[N].switch, FIXES[N].what, place::<N>);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::testing::Image;

    #[test]
    fn what_comes_is_as_long_as_what_was_there() {
        for fix in &FIXES {
            assert!(!fix.places.is_empty());
            for (at, code, ours) in fix.places {
                assert_eq!(code.length(), ours.len(), "{} at {at:#x}", fix.switch);
            }
        }
    }

    /// The fix `n` in an image of the test's own, with what it writes alone.
    fn placed(n: usize) -> Image {
        let image = Image::new();
        for (at, _, ours) in FIXES[n].places {
            image.write(*at, ours);
        }
        image
    }

    /// The function at `at` of the image.
    fn function(image: &Image, at: usize) -> *const () {
        (image.base() + at) as *const ()
    }

    #[test]
    fn glass_after_the_water_is_drawn_as_all_else_after_it() {
        let (image, at) = (placed(GLASS), FIXES[GLASS].places[0].0);
        // (list, after water): push rsi; push rdi; mov esi, ecx; mov edi, edx. Behind it: sete al; movzx eax, al; pop rdi; pop rsi; ret.
        image.write(at - 6, &[0x56, 0x57, 0x89, 0xCE, 0x89, 0xD7]);
        image.write(at + 8, &[0x0F, 0x94, 0xC0, 0x0F, 0xB6, 0xC0, 0x5F, 0x5E, 0xC3]);
        // SAFETY: the code above, which keeps the registers a function has to.
        let without = unsafe { std::mem::transmute::<*const (), extern "system" fn(u32, u32) -> u32>(function(&image, at - 6)) };
        for list in 0..0x40 {
            let glass = list == 0x0B || list == 0x2B;
            assert_eq!((without(list, 0), without(list, 1)), (u32::from(glass), 0), "{list:#x}");
        }
    }

    #[test]
    fn the_shadows_take_the_effect_there_is() {
        let (image, at) = (placed(SETTINGS), FIXES[SETTINGS].places[0].0);
        image.write(0x84d_ca20, &0x4EA1_u64.to_le_bytes());
        image.write(at + 7, &[0x48, 0x89, 0xC8, 0xC3]); // mov rax, rcx; ret
        // SAFETY: the code above.
        let effect = unsafe { std::mem::transmute::<*const (), extern "system" fn(usize) -> u64>(function(&image, at)) };
        assert_eq!(effect(0), 0x4EA1);
    }

    #[test]
    fn what_is_asked_for_after_the_first_look_waits() {
        let (image, at) = (placed(SETTINGS), FIXES[SETTINGS].places[1].0);
        // (first look): push rbx; mov ebx, ecx. Behind it the title's test al, al; then whether it is made anew. At the title's distance the end without.
        image.write(at - 3, &[0x53, 0x89, 0xCB]);
        image.write(at + 20, &[0x84, 0xC0, 0x0F, 0x95, 0xC0, 0x0F, 0xB6, 0xC0, 0x5B, 0xC3]);
        image.write(0x23c_f593, &[0x31, 0xC0, 0x5B, 0xC3]);
        // SAFETY: the code above, which keeps the register a function has to.
        let anew = unsafe { std::mem::transmute::<*const (), extern "system" fn(u32) -> u32>(function(&image, at - 3)) };
        for (first, asked, made) in [(1, 1, 1), (1, 0, 0), (0, 1, 0), (0, 0, 0)] {
            image.write(0x75d_e420, &[asked]);
            assert_eq!(anew(first), made, "{first} {asked}");
        }
    }

    #[test]
    fn a_picture_has_the_milliseconds_of_the_clock() {
        let (image, at) = (placed(MILLISECONDS), FIXES[MILLISECONDS].places[0].0);
        image.write(at - 3, &[0x44, 0x89, 0xC0]); // mov eax, r8d
        image.write(at + 7, &[0xC3]);
        // SAFETY: the code above; it writes into the timer given.
        let tell = unsafe { std::mem::transmute::<*const (), extern "system" fn(*mut u32, u32, u32)>(function(&image, at - 3)) };
        for (rate, late) in [(30, 1.0), (60, 4.0), (144, 13.6)] {
            let (mut rest, mut timer, mut clock, mut told, mut before) = (0.0_f32, [0_u32; 8], 0, 0, 0);
            for _ in 0..60 * rate {
                let with_rest = 1000.0 / rate as f32 + rest;
                rest = with_rest.fract();
                clock += with_rest as u32;
                before += 1000 / rate;
                tell(timer.as_mut_ptr(), 1000 / rate, with_rest as u32);
                told += timer[4];
            }
            assert!(told == clock && (59_990..=60_001).contains(&told), "{rate}: {told} of {clock}");
            assert!((100.0 - f64::from(before) / 600.0 - late).abs() < 0.1, "{rate}: {before}");
        }
    }

    /// The list another thread sees while it is taken over has no number without its parts.
    #[test]
    fn a_list_is_counted_when_it_is_whole() {
        use std::cell::RefCell;
        const START: usize = 0x545_9260;
        const PART: usize = 160;
        #[repr(C)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        struct List {
            parts: usize,
            count: u16,
            room: u16,
        }
        thread_local! {
            static MEMORY: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
            static SEEN: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
        }
        extern "system" fn look(list: *const List) {
            // SAFETY: the test's list; this thread alone writes it.
            SEEN.with_borrow_mut(|seen| seen.push(unsafe { (&raw const (*list).count).read_volatile() }));
        }
        extern "system" fn memory(alignment: usize, bytes: usize, list: *const List) -> usize {
            assert_eq!(alignment, 8);
            look(list);
            MEMORY.with_borrow_mut(|memory| {
                *memory = vec![0; bytes / 8];
                memory.as_ptr() as usize
            })
        }
        let call = |to: *const ()| [&[0x48, 0xB8][..], &(to as u64).to_le_bytes(), &[0xFF, 0xD0]].concat();
        let image = placed(PART_LIST);
        let ours: Vec<_> = FIXES[PART_LIST].places.iter().map(|(at, _, ours)| (*at, *ours)).collect();
        // Around what the fix writes, at the title's distances, short work of the test's own.
        image.write(START, &[0x90; 0x1CA]);
        // push rbx, rsi, rdi, r14; sub rsp, 28h; mov rbx, rcx; mov rdi, rdx; movzx ecx, [rcx+8]; movzx eax, [rdx+8]; cmp cx, ax; je +1b9h
        image.write(START, &[0x53, 0x56, 0x57, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCB, 0x48, 0x89, 0xD7]);
        image.write(START + 15, &[0x0F, 0xB7, 0x49, 0x08, 0x0F, 0xB7, 0x42, 0x08, 0x66, 0x39, 0xC1, 0x0F, 0x84, 0x99, 0x01, 0, 0]);
        // lea rdx, [rax+rax*4]; mov r8, rbx; its memory; mov rsi, rax; mov [rbx], rsi
        let asks = [&[0x48, 0x8D, 0x14, 0x80, 0x49, 0x89, 0xD8][..], &call(memory as *const ()), &[0x48, 0x89, 0xC6, 0x48, 0x89, 0x33]].concat();
        image.write(START + 0x3E, &asks);
        // je +1aah; mov rax, [rdi]; imul rcx, rcx, 0a0h; add rcx, rax; xor edx, edx
        image.write(START + 0x73, &[0x0F, 0x84, 0x31, 0x01, 0, 0, 0x48, 0x8B, 0x07, 0x48, 0x69, 0xC9, 0xA0, 0, 0, 0, 0x48, 0x01, 0xC1, 0x31, 0xD2]);
        // lea r9, [rax+rdx+0a0h]; mov r8, [rax+rdx]; mov [rsi+rdx], r8
        image.write(START + 0x91, &[0x4C, 0x8D, 0x8C, 0x10, 0xA0, 0, 0, 0, 0x4C, 0x8B, 0x04, 0x10, 0x4C, 0x89, 0x04, 0x16]);
        // mov r8, [rax+rdx+90h]; mov [rsi+rdx+90h], r8; a look from aside; add rdx, 0a0h; cmp r9, rcx
        let last = [
            &[0x4C, 0x8B, 0x84, 0x10, 0x90, 0, 0, 0, 0x4C, 0x89, 0x84, 0x16, 0x90, 0, 0, 0][..],
            &[0x50, 0x51, 0x52, 0x41, 0x51, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xD9],
            &call(look as *const ()),
            &[0x48, 0x83, 0xC4, 0x20, 0x41, 0x59, 0x5A, 0x59, 0x58, 0x48, 0x81, 0xC2, 0xA0, 0, 0, 0, 0x49, 0x39, 0xC9],
        ]
        .concat();
        image.write(START + 0xFC, &last);
        image.write(START + 0x1AA, &[0x48, 0x83, 0xC4, 0x28, 0x41, 0x5E, 0x5F, 0x5E, 0x5B, 0xC3]);
        image.write(START + 0x1B9, &[0x48, 0x8B, 0x33, 0xE9, 0xAF, 0xFE, 0xFF, 0xFF]); // mov rsi, [rbx]; jmp to the test of cx
        image.write(START + 0x1C1, &[0x48, 0xC7, 0x03, 0, 0, 0, 0, 0xEB, 0xE0]); // mov qword ptr [rbx], 0; jmp +1aah
        for (at, ours) in ours {
            image.write(at, ours);
        }
        // SAFETY: the code above on lists of the test's own; it keeps the registers a function has to.
        let take_over = unsafe { std::mem::transmute::<*const (), extern "system" fn(*mut List, *const List)>(function(&image, START)) };
        let kept: Vec<u64> = (0..2 * PART / 8).map(|_| 0).collect();
        for before in [0_u16, 2] {
            for count in [0_u16, 1, 2, 7] {
                let parts: Vec<u64> = (0..usize::from(count) * PART / 8).map(|word| 0x1122_3344_5566_0000 + word as u64).collect();
                let from = List { parts: parts.as_ptr() as usize, count, room: count };
                let mut to = List { parts: if before == 0 { 0 } else { kept.as_ptr() as usize }, count: before, room: before };
                let was = to;
                SEEN.take();
                take_over(&raw mut to, &raw const from);
                assert_eq!((to.count, to.room), (count, count));
                let seen = SEEN.take();
                if before == count {
                    assert_eq!(to, was);
                    continue;
                }
                assert!(seen.iter().all(|&n| n == 0), "{before} to {count}: {seen:?}");
                if count == 0 {
                    assert_eq!(to.parts, 0);
                    continue;
                }
                MEMORY.with_borrow(|memory| {
                    assert_eq!(to.parts, memory.as_ptr() as usize);
                    for (ours, theirs) in memory.chunks(PART / 8).zip(parts.chunks(PART / 8)) {
                        assert_eq!([ours[0], ours[15], ours[18]], [theirs[0], theirs[15], theirs[18]]);
                    }
                });
            }
        }
    }
}
