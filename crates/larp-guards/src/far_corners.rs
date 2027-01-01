//! The far corners of the area in which the title draws nearby things at full detail, worked out again in double precision (`LARP_FAR_CORNERS`).
//! No guard, and not among those `LARP_GUARDS=0` leaves out: it changes what is drawn.
//!
//! The title finds each far corner by multiplying the view's camera, projection and viewport (row-vector 4x4 matrices of f32) and inverting the product in
//! f32, with reciprocal estimates. The far plane is some 10,000 units out and the near plane at 0.05, so the product is ill-conditioned: at depth 1 a point's
//! `w` is about 1e-4 before the divide, and its rounding moves each far corner by a median of 200 units (up to 850) from one frame to the next with the camera
//! still. The title's test of which nearby objects take their most detailed level reads that area, so those at its edge, flowers beside the player, drop
//! out for single frames. Each of the cull view build's eight calls of the title's corner function calls [`corner`] instead, which lets the title work out
//! both points as it does, then puts the far one it works out from the same matrices in f64 over the title's.
//!
//! On by default; `LARP_FAR_CORNERS=0` (or `off`) leaves the title its own.
//!
//! From Suspect 3.3.0 (DKSus17, `suspect-game/src/cull_area.rs` and `hooks/cull_area.rs`), ported from PengVIn (`crates/pengvin-game/src/cull_area.rs`,
//! unstable `ca1766e`), which found it, as 808squigg brought it to Fidelity (`9785735`); all GPL-3.0-or-later. Changed 2027-01-01 for Satella: in one file,
//! placed as the guards are.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::place::{self, DetourError};

/// The title's `view_corner(slot, x, y, near, far)`: the point at depth 0 of the viewport's `(x, y)` out at `near`, the one at depth 1 at `far`, `w` 1.
type Corner = unsafe extern "system" fn(*const u8, f32, f32, *mut [f32; 4], *mut [f32; 4]);

const CORNER: usize = 0x55C_A220;
/// sub rsp,88h; vmovaps [rsp+70h..0],xmm13..xmm6 (eight); vmovaps xmm5,[rcx+90h]; vbroadcastss xmm0,[rcx+44h]; vmovaps xmm8,[rcx+0B0h];
/// vbroadcastss xmm9,[rcx+4Ch]; vmovaps xmm6,[rcx+80h]; vbroadcastss xmm3,[rcx+40h]; vmovaps xmm7,[rcx+0A0h].
const CORNER_IS: [u8; 104] = [
    0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00, 0xC5, 0x78, 0x29, 0x6C, 0x24, 0x70, 0xC5, 0x78, 0x29, 0x64, 0x24, 0x60, 0xC5, 0x78, 0x29, 0x5C, 0x24, 0x50, 0xC5,
    0x78, 0x29, 0x54, 0x24, 0x40, 0xC5, 0x78, 0x29, 0x4C, 0x24, 0x30, 0xC5, 0x78, 0x29, 0x44, 0x24, 0x20, 0xC5, 0xF8, 0x29, 0x7C, 0x24, 0x10, 0xC5, 0xF8, 0x29,
    0x34, 0x24, 0xC5, 0xF8, 0x28, 0xA9, 0x90, 0x00, 0x00, 0x00, 0xC4, 0xE2, 0x79, 0x18, 0x41, 0x44, 0xC5, 0x78, 0x28, 0x81, 0xB0, 0x00, 0x00, 0x00, 0xC4, 0x62,
    0x79, 0x18, 0x49, 0x4C, 0xC5, 0xF8, 0x28, 0xB1, 0x80, 0x00, 0x00, 0x00, 0xC4, 0xE2, 0x79, 0x18, 0x59, 0x40, 0xC5, 0xF8, 0x28, 0xB9, 0xA0, 0x00, 0x00, 0x00,
];
/// The cull view build's direct calls of it: four for the area of five points, four for the one of eight.
const CALLS: [(usize, [u8; 5]); 8] = [
    (0xA1_C6C9, [0xE8, 0x52, 0xDB, 0xBA, 0x04]),
    (0xA1_C6E6, [0xE8, 0x35, 0xDB, 0xBA, 0x04]),
    (0xA1_C703, [0xE8, 0x18, 0xDB, 0xBA, 0x04]),
    (0xA1_C720, [0xE8, 0xFB, 0xDA, 0xBA, 0x04]),
    (0xA1_C8AB, [0xE8, 0x70, 0xD9, 0xBA, 0x04]),
    (0xA1_C8CD, [0xE8, 0x4E, 0xD9, 0xBA, 0x04]),
    (0xA1_C8EF, [0xE8, 0x2C, 0xD9, 0xBA, 0x04]),
    (0xA1_C914, [0xE8, 0x07, 0xD9, 0xBA, 0x04]),
];
/// Where a view slot keeps its camera, projection and viewport.
const MATRICES: [usize; 3] = [0x40, 0x80, 0x200];

/// The title's function in the image, set before the first call is changed.
static TITLE: AtomicUsize = AtomicUsize::new(0);

/// In place of the title's `view_corner` at the cull view build's calls.
///
/// # Safety
/// Called only from the calls [`put`] changed, with the title function's arguments: `slot` a view slot, `near` and `far` its points.
unsafe extern "system" fn corner(slot: *const u8, x: f32, y: f32, near: *mut [f32; 4], far: *mut [f32; 4]) {
    // SAFETY: the corner function of this image, compared before any call was changed; the arguments are its own, and the slot is the one it has just read.
    unsafe {
        let title = std::mem::transmute::<usize, Corner>(TITLE.load(Ordering::Acquire));
        title(slot, x, y, near, far);
        let [camera, projection, viewport] = MATRICES.map(|at| slot.add(at).cast::<[f32; 16]>().read_unaligned());
        if let Some(point) = far_point(&camera, &projection, &viewport, x, y) {
            far.write_unaligned(point);
        }
    }
}

/// Puts it in the image at `base` if that is the build it is for and the switch has not turned it off. Before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    super::guard::install(blake3_hex, base, "LARP_FAR_CORNERS", "the far corners of the detailed area are worked out in double precision", put);
}

/// All eight calls, or none: an error on the way gives the calls before it their own bytes back.
///
/// # Safety
/// The image is mapped at `base` and no title thread runs yet; for the build the addresses are from.
unsafe fn put(base: usize) -> Result<(), DetourError> {
    // SAFETY: the caller's promise; direct calls of the function compared with them, aimed at one of its signature.
    unsafe {
        super::guard::compare(base, &[(CORNER, &CORNER_IS)])?;
        for (at, call) in &CALLS {
            super::guard::compare(base, &[(*at, call)])?;
        }
        TITLE.store(base + CORNER, Ordering::Release);
        for (done, (at, call)) in CALLS.iter().enumerate() {
            if let Err(e) = place::call_site(base + at, call, corner as *const () as usize) {
                for (at, call) in &CALLS[..done] {
                    let now: [u8; 5] = ((base + at) as *const [u8; 5]).read_unaligned();
                    place::patch(base + at, &now[..], call)?;
                }
                return Err(e);
            }
        }
    }
    Ok(())
}

type Matrix = [[f64; 4]; 4];

fn widened(m: &[f32; 16]) -> Matrix {
    std::array::from_fn(|r| std::array::from_fn(|c| f64::from(m[r * 4 + c])))
}

fn product(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

/// Gauss-Jordan with partial pivoting; `None` for a matrix with no inverse.
fn inverse(m: &Matrix) -> Option<Matrix> {
    let mut a = *m;
    let mut inv: Matrix = std::array::from_fn(|r| std::array::from_fn(|c| if r == c { 1.0 } else { 0.0 }));
    for col in 0..4 {
        let pivot = (col..4).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))?;
        a.swap(pivot, col);
        inv.swap(pivot, col);
        let d = a[col][col];
        if d == 0.0 || !d.is_finite() {
            return None;
        }
        for c in 0..4 {
            a[col][c] /= d;
            inv[col][c] /= d;
        }
        for r in (0..4).filter(|&r| r != col) {
            let k = a[r][col];
            for c in 0..4 {
                a[r][c] -= k * a[col][c];
                inv[r][c] -= k * inv[col][c];
            }
        }
    }
    Some(inv)
}

/// The world point that `camera`, `projection` and `viewport` put at `(x, y)` in the viewport at depth 1, as the title's function gives it (`w` 1), worked out
/// in f64. `None` when the three have no inverse or the point is at infinity: the title's own point then stands.
fn far_point(camera: &[f32; 16], projection: &[f32; 16], viewport: &[f32; 16], x: f32, y: f32) -> Option<[f32; 4]> {
    let from_viewport = inverse(&product(&product(&widened(camera), &widened(projection)), &widened(viewport)))?;
    let at = [f64::from(x), f64::from(y), 1.0, 1.0];
    let h: [f64; 4] = std::array::from_fn(|c| (0..4).map(|k| at[k] * from_viewport[k][c]).sum());
    if h[3] == 0.0 || !h.iter().all(|v| v.is_finite()) {
        return None;
    }
    Some([(h[0] / h[3]) as f32, (h[1] / h[3]) as f32, (h[2] / h[3]) as f32, 1.0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::testing::Image;

    const AT: [f32; 3] = [-3805.496, -6096.4756, 2592.5566];
    const CORNERS: [(f32, f32); 4] = [(0.0, 0.0), (416.0, 0.0), (416.0, 240.0), (0.0, 240.0)];

    /// A camera at `c` turned a quarter turn about z (world x is its y, world y its -x), with the title's projection (no jitter) and its 416x240 cull viewport.
    fn title_like(c: [f32; 3]) -> [[f32; 16]; 3] {
        [
            [0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, c[1], -c[0], -c[2], 1.0],
            [1.218_750_1, 0.0, 0.0, 0.0, 0.0, 2.166_667, 0.0, 0.0, 0.0, 0.0, -1.000_005, -1.0, 0.0, 0.0, -0.050_000_25, 0.0],
            [208.0, 0.0, 0.0, 0.0, 0.0, -120.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 208.0, 120.0, 0.0, 1.0],
        ]
    }

    #[test]
    fn far_corners_lie_on_the_far_plane_through_the_viewport_corners() {
        let [camera, projection, viewport] = title_like(AT);
        let p = |i: usize| f64::from(projection[i]);
        // Depth 1: (z p10 + p14) / (z p11) = 1, so the far plane is at z = p14 / (p11 - p10).
        let z = p(14) / (p(11) - p(10));
        for ((x, y), (ndc_x, ndc_y)) in CORNERS.into_iter().zip([(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)]) {
            let seen = [ndc_x * -z / p(0), ndc_y * -z / p(5), z];
            let want = [f64::from(AT[0]) + seen[1], f64::from(AT[1]) - seen[0], f64::from(AT[2]) + seen[2]];
            let got = far_point(&camera, &projection, &viewport, x, y).expect("an invertible view");
            for k in 0..3 {
                assert!((f64::from(got[k]) - want[k]).abs() < 0.01, "({x}, {y}): {got:?} against {want:?}");
            }
            assert_eq!(got[3], 1.0);
        }
    }

    /// With the camera still, the projection still changes every frame by the upscaler's jitter (under a pixel). The far corners then move by what that moves
    /// them at the far plane, some ten units, not by the hundreds the same sums give in f32 (at this size a median of 237, 1,429 at worst).
    #[test]
    fn a_still_camera_s_far_corners_move_by_its_jitter_alone() {
        let [camera, projection, viewport] = title_like(AT);
        let far = |x: f32, y: f32, jx: f32, jy: f32| {
            let mut p = projection;
            p[8] = 2.0 * jx / 960.0;
            p[9] = 2.0 * jy / 544.0;
            far_point(&camera, &p, &viewport, x, y).expect("an invertible view")
        };
        for (x, y) in CORNERS {
            let points = [(0.5, 0.5), (-0.5, 0.5), (0.5, -0.5), (-0.5, -0.5)].map(|(jx, jy)| far(x, y, jx, jy));
            for a in &points {
                for b in &points {
                    let moved = (0..3).map(|k| (f64::from(a[k]) - f64::from(b[k])).powi(2)).sum::<f64>().sqrt();
                    // One pixel of 960x544 at 10,000 units: 17 across, 17 down.
                    assert!(moved < 40.0, "({x}, {y}) moved {moved} units with the camera still");
                }
            }
        }
    }

    #[test]
    fn a_view_with_no_inverse_leaves_the_title_its_point() {
        let [camera, mut projection, viewport] = title_like([0.0; 3]);
        projection[0] = 0.0;
        assert_eq!(far_point(&camera, &projection, &viewport, 0.0, 0.0), None);
    }

    /// The function's own first bytes, then: near and far all ones, the registers back, `ret`. And eight callers that pass their arguments on.
    fn title() -> Image {
        let image = Image::new();
        let mut code = CORNER_IS.to_vec();
        code.extend([0xC4, 0xE2, 0x79, 0x18, 0x05, 0x52, 0x00, 0x00, 0x00]); // vbroadcastss xmm0,[rip+52h]: ONE, behind the code
        code.extend([0xC4, 0xC1, 0x78, 0x11, 0x01]); // vmovups [r9],xmm0
        code.extend([0x48, 0x8B, 0x84, 0x24, 0xB0, 0x00, 0x00, 0x00]); // mov rax,[rsp+0B0h]: the fifth argument
        code.extend([0xC5, 0xF8, 0x11, 0x00]); // vmovups [rax],xmm0
        code.extend([0xC5, 0xF8, 0x28, 0x34, 0x24]); // vmovaps xmm6,[rsp]
        code.extend([0xC5, 0xF8, 0x28, 0x7C, 0x24, 0x10]); // vmovaps xmm7,[rsp+10h]
        for (reg, at) in [(0x44, 0x20), (0x4C, 0x30), (0x54, 0x40), (0x5C, 0x50), (0x64, 0x60), (0x6C, 0x70)] {
            code.extend([0xC5, 0x78, 0x28, reg, 0x24, at]); // vmovaps xmm8..xmm13,[rsp+at]
        }
        code.extend([0x48, 0x81, 0xC4, 0x88, 0x00, 0x00, 0x00, 0xC3]); // add rsp,88h; ret
        let one = CORNER_IS.len() + 9 + 0x52;
        code.resize(one, 0xCC);
        code.extend(1.0_f32.to_le_bytes());
        image.write(CORNER, &code);
        for (at, call) in &CALLS {
            // sub rsp,38h; mov rax,[rsp+60h]; mov [rsp+20h],rax; call corner; add rsp,38h; ret
            image.write(at - 14, &[0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B, 0x44, 0x24, 0x60, 0x48, 0x89, 0x44, 0x24, 0x20]);
            image.write(*at, call);
            image.write(at + 5, &[0x48, 0x83, 0xC4, 0x38, 0xC3]);
        }
        image
    }

    #[repr(align(16))]
    struct Slot([u8; 0x240]);

    fn slot(matrices: &[[f32; 16]; 3]) -> Slot {
        let mut slot = Slot([0; 0x240]);
        for (at, m) in MATRICES.iter().zip(matrices) {
            for (i, v) in m.iter().enumerate() {
                slot.0[at + i * 4..][..4].copy_from_slice(&v.to_le_bytes());
            }
        }
        slot
    }

    fn asked(image: &Image, call: usize, slot: &Slot, x: f32, y: f32) -> [[f32; 4]; 2] {
        let (mut near, mut far) = ([0.0; 4], [0.0; 4]);
        // SAFETY: the test's caller at that call; the slot and the two points are its own.
        unsafe { std::mem::transmute::<usize, Corner>(image.base() + call - 14)(slot.0.as_ptr(), x, y, &mut near, &mut far) };
        [near, far]
    }

    #[test]
    fn each_of_the_eight_calls_gives_the_precise_far_point_and_the_title_s_near_one() {
        let image = title();
        let view = title_like(AT);
        let good = slot(&view);
        let mut flat = view;
        flat[1][0] = 0.0;
        let none = slot(&flat);
        for (at, _) in &CALLS {
            assert_eq!(asked(&image, *at, &good, 416.0, 240.0), [[1.0; 4]; 2], "the title's own, before");
        }
        // SAFETY: the test's image, in which nothing runs.
        unsafe { put(image.base()) }.expect("placed");
        for (at, _) in &CALLS {
            for (x, y) in CORNERS {
                let want = far_point(&view[0], &view[1], &view[2], x, y).expect("an invertible view");
                assert_eq!(asked(&image, *at, &good, x, y), [[1.0; 4], want]);
                assert_eq!(asked(&image, *at, &none, x, y), [[1.0; 4]; 2], "no inverse: the title's");
            }
        }
    }

    #[test]
    fn other_code_at_any_place_changes_none() {
        for wrong in [CORNER + 50, CALLS[0].0 + 1, CALLS[7].0 + 4] {
            let image = title();
            let byte = image.read(wrong, 1)[0];
            image.write(wrong, &[byte ^ 1]);
            let before: Vec<_> = CALLS.iter().map(|(at, _)| image.read(*at, 5)).collect();
            // SAFETY: the test's image, in which nothing runs.
            assert!(unsafe { put(image.base()) }.is_err());
            assert_eq!(CALLS.iter().map(|(at, _)| image.read(*at, 5)).collect::<Vec<_>>(), before, "{wrong:#x}");
        }
    }
}
