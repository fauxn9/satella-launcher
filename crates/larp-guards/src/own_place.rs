//! A thing drawn beside its entity's place does not count as moving for the light from walls and floors (`LARP_OWN_PLACE`).
//!
//! Each thing in the ray-traced scene says how far it went since the last picture. A ray that hits something moving has the light's probes around it forget
//! what they gathered, so that light follows a car or a person. The title takes the entity's place now less the thing's place in the last picture, which
//! each kind of thing gives itself. One kind has a matrix of its own, the entity's times an offset: caps and bags on a shop's shelves, for one. For it the
//! number was the offset, up to a metre, in every picture and with nothing moving: all probes around such a shelf forgot their light each time, and the
//! light on it flickered.
//!
//! Here such a thing's own place now is what its own last place is taken from. Both stand in it when the title comes to this.
//!
//! On by default; `LARP_OWN_PLACE=0` (or `off`) leaves the title's code. From Tequila 1.1.0 (`drawn_steps.rs`, r3d, GPL-3.0-or-later).

use super::code::Code;
use super::place::{self, DetourError};

/// The entity's place, `vmovdqa xmm0, [rbx+70h]`: rbx is the entity, rdi the thing. What is behind it writes rax, rcx and the flags before it reads them.
const ENTITY_S: (usize, Code) = (0x8_faa3, Code::new(5, 0xa367_2e93_40b0_8aa7));
const BEHIND: (usize, Code) = (0x8_faa8, Code::new(19, 0x7730_b1c7_4d62_0e66));
/// The question for the thing's matrix in the last picture, by its table at b8h; and what answers it for a thing with one of its own.
const ASKED: (usize, Code) = (0x8_fad5, Code::new(6, 0xf318_f8fa_790a_0b42));
const ITS_OWN: (usize, Code) = (0x55b_f750, Code::new(16, 0xf914_c6d5_a3b4_105c));

/// `code` is the title's instruction at [`ENTITY_S`]; the thing's own place replaces it where `its_own` is what answers for it.
fn stub(code: &[u8], its_own: usize) -> Vec<u8> {
    let mut stub = code.to_vec();
    stub.extend([0x48, 0x8b, 0x07, 0x48, 0xb9]); // mov rax, [rdi]; mov rcx, its_own
    stub.extend((its_own as u64).to_le_bytes());
    stub.extend([0x48, 0x39, 0x88, 0xb8, 0x00, 0x00, 0x00]); // cmp [rax+b8h], rcx
    stub.extend([0x75, 0x08]); // jne past the next
    stub.extend([0xc5, 0xf9, 0x6f, 0x87, 0x90, 0x01, 0x00, 0x00]); // vmovdqa xmm0, [rdi+190h]
    stub.push(0xc3); // ret
    stub
}

unsafe fn place(base: usize) -> Result<(), DetourError> {
    // SAFETY: the build the places are for, mapped at `base`, of which nothing runs yet; the stub writes only what the code behind it writes first.
    unsafe {
        for (at, code) in [BEHIND, ASKED, ITS_OWN] {
            code.read(base + at).ok_or(DetourError::OtherCode(base + at))?;
        }
        let code = ENTITY_S.1.read(base + ENTITY_S.0).ok_or(DetourError::OtherCode(base + ENTITY_S.0))?;
        place::call_stub(base + ENTITY_S.0, &ENTITY_S.1, &stub(&code, base + ITS_OWN.0))
    }
}

/// Puts it in the image at `base`, if it is the build it is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_OWN_PLACE", "a thing drawn beside its entity's place does not count as moving", place);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree};

    #[repr(align(16))]
    struct Bytes([u8; 0x200]);

    #[test]
    fn a_thing_s_own_last_place_is_taken_from_its_own_place() {
        const OWN: usize = 0x1_4000_1230;
        // push rdi; push rbx; mov rdi, rcx; mov rbx, rdx; call the stub; movd eax, xmm0; pop rbx; pop rdi; ret
        let mut code = vec![0x57, 0x53, 0x48, 0x89, 0xcf, 0x48, 0x89, 0xd3, 0xe8, 0x07, 0, 0, 0, 0x66, 0x0f, 0x7e, 0xc0, 0x5b, 0x5f, 0xc3];
        code.extend(stub(&[0xc5, 0xf9, 0x6f, 0x43, 0x70], OWN));
        for (answers, taken) in [(OWN, 1), (OWN + 0x10, 2)] {
            let mut table = [0usize; 0x20];
            table[0xb8 / 8] = answers;
            let (mut thing, mut entity) = (Bytes([0; 0x200]), Bytes([0; 0x200]));
            thing.0[..8].copy_from_slice(&(table.as_ptr() as usize).to_le_bytes());
            (thing.0[0x190], entity.0[0x70]) = (1, 2);
            // SAFETY: a page of the test's own with the code in it, which keeps what a function has to keep.
            unsafe {
                let page = VirtualAlloc(std::ptr::null(), code.len(), MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
                assert!(!page.is_null());
                page.cast::<u8>().copy_from_nonoverlapping(code.as_ptr(), code.len());
                let run: extern "system" fn(*const u8, *const u8) -> u32 = std::mem::transmute(page);
                assert_eq!(run(thing.0.as_ptr(), entity.0.as_ptr()), taken);
                VirtualFree(page, 0, MEM_RELEASE);
            }
        }
    }
}
