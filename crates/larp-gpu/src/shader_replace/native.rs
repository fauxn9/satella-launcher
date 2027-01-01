//! Programs for the native root signature that take the place of the translations.
//!
//! - [`STEADY`], the steady resolve of indirect light, where it is asked for (`LARP_GI_STEADY`).
//! - [`REWRITTEN`] (off by default, on where `LARP_SHADER_REPLACE` asks for replacements or `LARP_REWRITTEN_SHADERS=1`
//!   for these alone; `LARP_SHADER_REPLACE=0` runs every shader as translated and `LARP_SHADER_REPLACE_SKIP` leaves out
//!   those it names): twenty-six of the title's own computes written again by hand, which find the same with less work
//!   of the card. The translation of a program written for the console's card keeps
//!   that card's way of doing: textures read one texel at a time where one read brings four, products checked for a
//!   zero that must win over an infinity where neither can be, bytes put together from words, a wave of 64 lanes played
//!   by two of 32. The bodies are those of the Coroq contributors (the light, the sorts of pieces), of recompdev
//!   (Tequila; the cells of fog and of lights, the lights of a tile, the spread of the near blur and the brightest of
//!   each block; the marches through the air by way of Shiraz, the ray bins by way of Bedrock) and of sanzaru-js (Bedrock;
//!   the luminance grid, the uncovered pixels, the lighting tiles), all GPL-3.0-or-later, fitted to our root signature,
//!   then to our translations wherever the two did not agree; the merge sort, the culling
//!   of pieces and the waves of the sea are our own. Outside the game, on an RTX 2060, with the same inputs: the light
//!   gathers take 36 and 43 % less time, its resolve 34 %, the sorts of pieces 13 and 28 %, the marches through clouds
//!   about 13 %, the luminance grid about half, the uncovered pixels 39 %, the ray bins 72 to 88 %, the lighting tiles
//!   60 to 68 %, the merge sort 21 to 49 % from 4,096 elements on, the culling of pieces 26 to 45 % from 200 pieces on,
//!   the waves 39 to 54 %, the cells of fog 37 to 93 %, those of lights 2 to 42 %, the lights of a tile 17 to 89 %, the
//!   near blur 29 %, the brightest of each block 23 to 29 %. The sorts, the culling, the bins, the uncovered pixels, the
//!   lighting tiles, both kinds of cells, the lights of a tile, the near blur and the blocks give the same values; the
//!   light, the clouds, the grid and the waves differ by the rounding of their last digits. (Local addition, not of
//!   LarpMoreBetter's releases.)
//!
//! A program takes the place of a translation only where it reads what the translation reads, in the same places: each
//! entry below says where that is, and [`NativeReplacement::check_interface`] holds it against the linked pass.

use std::collections::BTreeMap;
use std::sync::Mutex;

use larp_shader_abi::pc::{
    PC_STATIC_VIEW_SRVS, PcBindingLocation, PcBindingSourceDesc, PcCbvBank, PcCbvBankSource, PcPassBlockAddr,
    PcPassCbvWordDesc, PcPassCbvWordKind, PcResourceAccess, PcStage,
};

use super::gi_steady;
use crate::shader_cache::pc::PcCachedShader;

pub(crate) type TableEntry = (u8, u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Image(TableEntry),
    Raw(TableEntry, PcBindingLocation),
}

/// A view the program picks from the view heap: `at` holds its number, `bias` where its bytes begin in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Picked {
    pub(crate) entry: TableEntry,
    pub(crate) access: PcResourceAccess,
    pub(crate) at: PcBindingLocation,
    pub(crate) bias: Option<PcBindingLocation>,
}

pub(crate) struct NativeReplacement {
    pub(crate) file: &'static str,
    pub(crate) dxil: &'static [u8],
    pub(crate) root_blob_sha256: [u8; 32],
    pub(crate) banks: &'static [(PcCbvBank, TableEntry)],
    pub(crate) srvs: &'static [View],
    pub(crate) uavs: &'static [View],
    /// The title's words behind `b2`, for a program that reads them.
    pub(crate) pass_words: &'static [PcPassCbvWordDesc],
    /// The views of a program without the static table.
    pub(crate) picked: &'static [Picked],
}

const ROOT_BLOB_SHA256: [u8; 32] = [
    0x2e, 0x9d, 0x81, 0x96, 0x05, 0x1d, 0x37, 0xce, 0xfa, 0xaa, 0x9d, 0xe4, 0x76, 0xa9, 0xf7, 0x40, 0x0a, 0x05, 0x84,
    0x44, 0x15, 0x52, 0xe7, 0xa1, 0xc4, 0x21, 0x58, 0xb6, 0x19, 0x90, 0x48, 0xf5,
];

const fn pass_word(row: u32, component: u8) -> PcBindingLocation {
    PcBindingLocation::PassIdBlock(PcPassBlockAddr { index: row * 4 + component as u32, row, component })
}

/// Word `index` of `b5`.
const fn pass(index: u32) -> PcBindingLocation {
    pass_word(index / 4, (index % 4) as u8)
}

/// Word `dword` of `b4`.
const fn inline(dword: u8) -> PcBindingLocation {
    PcBindingLocation::InlineRoot { dword }
}

pub(crate) const STEADY: NativeReplacement = NativeReplacement {
    file: "34fb51b8a0312e82.compute.steady.pc.dxil",
    dxil: include_bytes!("../shaders/steady.pc.dxil"),
    root_blob_sha256: ROOT_BLOB_SHA256,
    banks: &[
        (PcCbvBank::FrameB0, (0, 120)),
        (PcCbvBank::ViewB1, (0, 123)),
        (PcCbvBank::DrawMaterialB3, (1, 28)),
        (PcCbvBank::PromoB9, (1, 27)),
    ],
    srvs: &[
        View::Image((0, 86)),
        View::Raw((1, 0), pass_word(1, 2)),
        View::Image((0, 56)),
        View::Image((1, 2)),
        View::Image((1, 6)),
        View::Raw((0, 23), PcBindingLocation::InlineRoot { dword: 1 }),
        View::Image((0, 58)),
        View::Image((1, 15)),
        View::Image((0, 65)),
        View::Image((1, 1)),
        View::Image((1, 14)),
        View::Image((1, 4)),
        View::Raw((0, 38), PcBindingLocation::InlineRoot { dword: 4 }),
        View::Image((1, 9)),
        View::Image((1, 7)),
        View::Image((1, 8)),
        View::Image((1, 11)),
        View::Image((0, 80)),
        View::Image((1, 5)),
        View::Image((1, 3)),
        View::Image((1, 13)),
        View::Image((1, 12)),
        View::Image((1, 10)),
    ],
    uavs: &[
        View::Image((1, 23)),
        View::Image((1, 20)),
        View::Image((1, 22)),
        View::Image((1, 21)),
        View::Image((1, 16)),
        View::Image((1, 18)),
        View::Image((1, 17)),
        View::Image((1, 19)),
        View::Image((1, 25)),
        View::Image((1, 24)),
        View::Image((1, 26)),
    ],
    pass_words: &[],
    picked: &[],
};

/// The DXIL `build.rs` makes of a program of `src/shaders/rewritten`.
macro_rules! rewritten {
    ($hash:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $hash, ".pc.dxil"))
    };
}

/// The constants of both gathers of diffuse light.
const GATHER_BANKS: &[(PcCbvBank, TableEntry)] =
    &[(PcCbvBank::FrameB0, (0, 123)), (PcCbvBank::ViewB1, (1, 17)), (PcCbvBank::DrawMaterialB3, (1, 18))];

/// What both gathers of diffuse light store.
const GATHER_UAVS: &[View] = &[
    View::Image((1, 15)),
    View::Image((1, 14)),
    View::Image((1, 11)),
    View::Image((1, 12)),
    View::Image((1, 13)),
    View::Image((1, 16)),
];

/// The gather of diffuse light, with the light that comes through thin things.
const THIN_GATHER: NativeReplacement = NativeReplacement {
    file: "940c2635dc1312f4.pc.dxil",
    dxil: rewritten!("940c2635dc1312f4"),
    root_blob_sha256: ROOT_BLOB_SHA256,
    banks: GATHER_BANKS,
    srvs: &[
        View::Raw((1, 3), pass(34)),
        View::Image((1, 1)),
        View::Image((0, 86)),
        View::Image((0, 56)),
        View::Image((0, 94)),
        View::Image((0, 58)),
        View::Image((0, 70)),
        View::Image((0, 78)),
        View::Image((0, 95)),
        View::Image((0, 113)),
        View::Raw((0, 31), pass(2)),
        View::Raw((0, 51), pass(14)),
        View::Image((0, 12)),
        View::Raw((0, 28), inline(5)),
        View::Image((1, 5)),
        View::Image((0, 52)),
        View::Image((0, 107)),
        View::Image((0, 48)),
        View::Raw((0, 35), pass(10)),
        View::Image((0, 100)),
        View::Raw((0, 33), pass(6)),
        View::Raw((0, 23), inline(2)),
        View::Image((1, 4)),
        View::Image((0, 92)),
        View::Image((0, 46)),
        View::Image((1, 8)),
        View::Image((1, 10)),
        View::Image((0, 79)),
        View::Image((1, 0)),
    ],
    uavs: GATHER_UAVS,
    pass_words: &[],
    picked: &[],
};

/// The gather of diffuse light without it.
const GATHER: NativeReplacement = NativeReplacement {
    file: "2dc364df5d3278b8.pc.dxil",
    dxil: rewritten!("2dc364df5d3278b8"),
    srvs: &[
        View::Image((1, 1)),
        View::Image((0, 86)),
        View::Image((0, 56)),
        View::Raw((1, 3), pass(26)),
        View::Image((0, 94)),
        View::Image((1, 5)),
        View::Raw((0, 31), pass(2)),
        View::Image((0, 58)),
        View::Raw((0, 28), inline(4)),
        View::Image((0, 48)),
        View::Image((0, 52)),
        View::Image((0, 107)),
        View::Raw((0, 35), pass(10)),
        View::Image((0, 100)),
        View::Raw((0, 33), pass(6)),
        View::Raw((0, 23), inline(1)),
        View::Image((0, 92)),
        View::Image((0, 46)),
        View::Image((1, 8)),
        View::Image((1, 10)),
        View::Image((0, 79)),
        View::Image((1, 0)),
    ],
    ..THIN_GATHER
};

/// The resolve of diffuse light over time: the title's own, where [`STEADY`] is another.
const LIGHT_RESOLVE: NativeReplacement =
    NativeReplacement { file: "34fb51b8a0312e82.pc.dxil", dxil: rewritten!("34fb51b8a0312e82"), ..STEADY };

const fn title_word(slot: u8, dword: u32) -> PcPassCbvWordDesc {
    PcPassCbvWordDesc { index: dword, stage: PcStage::Cs, slot, root_kind: PcPassCbvWordKind::Constants, dword }
}

/// The sort of the pieces of objects by what is seen of them.
const PIECE_SORT: NativeReplacement = NativeReplacement {
    file: "3b471c122be79b3e.pc.dxil",
    dxil: rewritten!("3b471c122be79b3e"),
    root_blob_sha256: ROOT_BLOB_SHA256,
    banks: &[],
    srvs: &[],
    uavs: &[],
    pass_words: &[title_word(1, 0), title_word(1, 1)],
    picked: &[
        Picked { entry: (0, 0), access: PcResourceAccess::ReadOnly, at: inline(0), bias: Some(inline(1)) },
        Picked { entry: (0, 1), access: PcResourceAccess::ReadOnly, at: inline(3), bias: Some(inline(4)) },
        Picked { entry: (0, 2), access: PcResourceAccess::ReadOnly, at: inline(6), bias: None },
        Picked { entry: (0, 3), access: PcResourceAccess::ReadWrite, at: inline(7), bias: None },
        Picked { entry: (0, 4), access: PcResourceAccess::ReadWrite, at: pass(0), bias: Some(pass(1)) },
    ],
};

/// The same sort within a ball and up to twelve walls.
const WALLED_PIECE_SORT: NativeReplacement =
    NativeReplacement { file: "764ca63daec9c616.pc.dxil", dxil: rewritten!("764ca63daec9c616"), ..PIECE_SORT };

/// The pieces of objects that are drawn, by their triangles. It picks the views the sort does.
const PIECE_CULLING: NativeReplacement = NativeReplacement {
    file: "9f017d9011377efa.pc.dxil",
    dxil: rewritten!("9f017d9011377efa"),
    pass_words: &[
        title_word(1, 0),
        title_word(1, 1),
        PcPassCbvWordDesc { index: 2, ..title_word(1, 3) },
        PcPassCbvWordDesc { index: 3, ..title_word(1, 2) },
    ],
    ..PIECE_SORT
};

/// The same within a ball and up to some walls.
const WALLED_PIECE_CULLING: NativeReplacement =
    NativeReplacement { file: "87bf9e3f2bf2f052.pc.dxil", dxil: rewritten!("87bf9e3f2bf2f052"), ..PIECE_CULLING };

/// The same for what the last picture's depth is to hide.
const LATE_PIECE_CULLING: NativeReplacement =
    NativeReplacement { file: "0452fc2d2e2fc4c3.pc.dxil", dxil: rewritten!("0452fc2d2e2fc4c3"), ..PIECE_CULLING };

/// The constants of a march through the air.
const AIR_BANKS: &[(PcCbvBank, TableEntry)] = &[
    (PcCbvBank::FrameB0, (0, 101)),
    (PcCbvBank::ViewB1, (0, 99)),
    (PcCbvBank::DrawMaterialB3, (0, 100)),
    (PcCbvBank::PromoB8, (1, 19)),
    (PcCbvBank::PromoB10, (1, 20)),
];

/// What a march through clouds picks from the view heap.
const AIR: [TableEntry; 47] = [
    (0, 6), (0, 8), (0, 9), (0, 11), (0, 19), (0, 20), (0, 24), (0, 25), (0, 26), (0, 31), (0, 34), (0, 35),
    (0, 36), (0, 40), (0, 42), (0, 43), (0, 50), (0, 53), (0, 64), (0, 66), (0, 67), (0, 71), (0, 75), (0, 79),
    (0, 80), (0, 83), (0, 87), (0, 89), (0, 92), (0, 97), (1, 0), (1, 1), (1, 2), (1, 4), (1, 5), (1, 6), (1, 8),
    (1, 9), (1, 10), (1, 11), (1, 12), (1, 13), (1, 14), (1, 15), (1, 16), (1, 17), (1, 18),
];

/// The same where the clouds have a sheet, which table 0 shows in 32 and 90.
const AIR_WITH_SHEET: [TableEntry; 49] = [
    (0, 6), (0, 8), (0, 9), (0, 11), (0, 19), (0, 20), (0, 24), (0, 25), (0, 26), (0, 31), (0, 32), (0, 34),
    (0, 35), (0, 36), (0, 40), (0, 42), (0, 43), (0, 50), (0, 53), (0, 64), (0, 66), (0, 67), (0, 71), (0, 75),
    (0, 79), (0, 80), (0, 83), (0, 87), (0, 89), (0, 90), (0, 92), (0, 97), (1, 0), (1, 1), (1, 2), (1, 4), (1, 5),
    (1, 6), (1, 8), (1, 9), (1, 10), (1, 11), (1, 12), (1, 13), (1, 14), (1, 15), (1, 16), (1, 17), (1, 18),
];

/// These entries where the link lays them: four in `b4`, the others in `b5`, in the order of the tables. A picture takes
/// a word; a buffer three of one row, its view, its length and where its bytes begin (in `b4` the last two change places).
const fn marched<const N: usize>(entries: [TableEntry; N]) -> [Picked; N] {
    let mut views = [Picked { entry: (0, 0), access: PcResourceAccess::ReadOnly, at: inline(0), bias: None }; N];
    let (mut in_b4, mut in_b5, mut view) = (0, 0, 0);
    while view < N {
        let entry = entries[view];
        let bytes = matches!(entry, (0, 6 | 8 | 9 | 11) | (1, 0 | 2));
        views[view].entry = entry;
        if matches!(entry, (1, 9..=18)) {
            views[view].access = PcResourceAccess::ReadWrite;
        }
        if matches!(entry, (0, 6 | 8 | 19 | 20)) {
            views[view].at = inline(in_b4);
            if bytes {
                views[view].bias = Some(inline(in_b4 + 1));
                in_b4 += 2;
            }
            in_b4 += 1;
        } else {
            if bytes {
                if in_b5 % 4 > 1 {
                    in_b5 += 4 - in_b5 % 4;
                }
                views[view].bias = Some(pass(in_b5 + 2));
            }
            views[view].at = pass(in_b5);
            in_b5 += if bytes { 3 } else { 1 };
        }
        view += 1;
    }
    views
}

macro_rules! march {
    ($hash:literal, $views:expr) => {
        NativeReplacement {
            file: concat!($hash, ".pc.dxil"),
            dxil: rewritten!($hash),
            root_blob_sha256: ROOT_BLOB_SHA256,
            banks: AIR_BANKS,
            srvs: &[],
            uavs: &[],
            pass_words: &[],
            picked: $views,
        }
    };
}

/// A view to read, named by word `at`.
const fn read(entry: TableEntry, at: PcBindingLocation) -> Picked {
    Picked { entry, access: PcResourceAccess::ReadOnly, at, bias: None }
}

/// A view to store in, named by word `at`.
const fn store(entry: TableEntry, at: PcBindingLocation) -> Picked {
    Picked { entry, access: PcResourceAccess::ReadWrite, at, bias: None }
}

/// A view of bytes, which begin in it where word `bias` says.
const fn from(view: Picked, bias: PcBindingLocation) -> Picked {
    Picked { bias: Some(bias), ..view }
}

/// The grid of the picture's luminances.
const LUMINANCE_GRID: NativeReplacement = NativeReplacement {
    file: "fd46520032208bed.pc.dxil",
    dxil: rewritten!("fd46520032208bed"),
    root_blob_sha256: ROOT_BLOB_SHA256,
    banks: &[(PcCbvBank::DrawMaterialB3, (1, 4))],
    srvs: &[],
    uavs: &[],
    pass_words: &[],
    picked: &[
        from(read((0, 4), inline(0)), inline(1)),
        read((1, 0), inline(3)),
        read((1, 1), inline(4)),
        read((1, 2), inline(5)),
        store((1, 3), inline(6)),
    ],
};

/// The pixels the last picture did not show.
const UNCOVERED_PIXELS: NativeReplacement = NativeReplacement {
    file: "488b12f581b37bfc.pc.dxil",
    dxil: rewritten!("488b12f581b37bfc"),
    banks: &[(PcCbvBank::DrawMaterialB3, (1, 8))],
    picked: &[
        from(read((1, 0), inline(0)), inline(1)),
        read((1, 1), inline(3)),
        read((1, 2), inline(4)),
        read((1, 3), inline(5)),
        read((1, 4), inline(6)),
        read((1, 5), inline(7)),
        store((1, 6), pass(0)),
        store((1, 7), pass(1)),
    ],
    ..LUMINANCE_GRID
};

/// The chunks of a pass's rays, by tile and class.
const RAY_BINS: NativeReplacement = NativeReplacement {
    file: "2809db6c31de483d.pc.dxil",
    dxil: rewritten!("2809db6c31de483d"),
    banks: &[(PcCbvBank::DrawMaterialB3, (1, 4))],
    picked: &[
        read((1, 0), inline(0)),
        store((1, 1), inline(1)),
        from(store((1, 2), inline(2)), inline(3)),
        store((1, 3), inline(4)),
    ],
    ..LUMINANCE_GRID
};

/// The chunks of the rays left of a pass.
const LEFT_RAY_BINS: NativeReplacement = NativeReplacement {
    file: "9d1d228b02e56a96.pc.dxil",
    dxil: rewritten!("9d1d228b02e56a96"),
    banks: &[(PcCbvBank::PromoB7, (0, 129))],
    pass_words: &[title_word(2, 0)],
    picked: &[
        from(read((0, 129), inline(0)), inline(1)),
        read((1, 0), inline(3)),
        from(store((1, 1), inline(4)), inline(5)),
        store((1, 2), inline(6)),
        store((1, 3), inline(7)),
    ],
    ..LUMINANCE_GRID
};

/// The first pass of the lighting by tiles.
const LIGHTING_TILES: NativeReplacement = NativeReplacement {
    file: "bad01f53f53248e5.pc.dxil",
    dxil: rewritten!("bad01f53f53248e5"),
    banks: &[
        (PcCbvBank::FrameB0, (0, 177)),
        (PcCbvBank::ViewB1, (0, 178)),
        (PcCbvBank::DrawMaterialB3, (1, 12)),
        (PcCbvBank::PromoB10, (1, 11)),
        (PcCbvBank::PromoB11, (1, 13)),
    ],
    picked: &[
        read((0, 4), inline(0)),
        read((0, 12), inline(1)),
        from(read((0, 22), inline(2)), inline(3)),
        from(read((0, 24), inline(5)), inline(6)),
        read((0, 52), pass(0)),
        read((0, 61), pass(1)),
        read((0, 73), pass(2)),
        read((0, 94), pass(3)),
        read((0, 96), pass(4)),
        read((0, 109), pass(5)),
        read((0, 124), pass(6)),
        from(read((0, 181), pass(8)), pass(11)),
        from(read((1, 0), pass(12)), pass(14)),
        from(read((1, 1), pass(16)), pass(18)),
        read((1, 2), pass(19)),
        from(store((1, 3), pass(20)), pass(21)),
        store((1, 4), pass(22)),
        store((1, 5), pass(23)),
        store((1, 6), pass(24)),
        store((1, 7), pass(25)),
        store((1, 8), pass(26)),
        store((1, 9), pass(27)),
        store((1, 10), pass(28)),
    ],
    ..LUMINANCE_GRID
};

/// One pass of a merge sort.
const MERGE_SORT: NativeReplacement = NativeReplacement {
    file: "f1eff11f31566a6e.pc.dxil",
    dxil: rewritten!("f1eff11f31566a6e"),
    banks: &[],
    pass_words: &[title_word(1, 0)],
    picked: &[
        from(read((0, 0), inline(0)), inline(1)),
        from(read((0, 1), inline(3)), inline(4)),
        from(store((0, 2), inline(6)), inline(7)),
    ],
    ..LUMINANCE_GRID
};

/// The waves of the sea, row by row.
const SEA_ROWS: NativeReplacement = NativeReplacement {
    file: "ddff4833d895caf0.pc.dxil",
    dxil: rewritten!("ddff4833d895caf0"),
    banks: &[(PcCbvBank::FrameB0, (0, 3))],
    picked: &[read((0, 0), inline(0)), store((0, 1), inline(1)), store((0, 2), inline(2))],
    ..LUMINANCE_GRID
};

/// The same, column by column: the surface.
const SEA_COLUMNS: NativeReplacement = NativeReplacement {
    file: "811d22a5c9d794db.pc.dxil",
    dxil: rewritten!("811d22a5c9d794db"),
    banks: &[],
    picked: &[
        read((0, 0), inline(0)),
        read((0, 1), inline(1)),
        store((0, 2), inline(2)),
        store((0, 3), inline(3)),
    ],
    ..LUMINANCE_GRID
};

/// The volumes of fog that touch each cell of the grid round the eye.
const FOG_CELLS: NativeReplacement = NativeReplacement {
    file: "7ddd1b511732d145.pc.dxil",
    dxil: rewritten!("7ddd1b511732d145"),
    banks: &[(PcCbvBank::PromoB7, (0, 100))],
    picked: &[
        from(read((0, 100), inline(0)), inline(1)),
        from(read((1, 0), inline(3)), inline(4)),
        store((1, 1), inline(6)),
    ],
    ..LUMINANCE_GRID
};

/// The lights that reach each cell of the same grid.
const LIGHT_CELLS: NativeReplacement = NativeReplacement {
    file: "d3e5b737ea7cc150.pc.dxil",
    dxil: rewritten!("d3e5b737ea7cc150"),
    banks: &[(PcCbvBank::PromoB7, (1, 3))],
    picked: &[
        read((0, 3), inline(0)),
        from(read((0, 22), inline(1)), inline(2)),
        from(read((1, 0), inline(4)), inline(5)),
        read((1, 1), inline(7)),
        store((1, 2), pass(0)),
        from(read((1, 3), pass(1)), pass(3)),
    ],
    ..LUMINANCE_GRID
};

/// The spread of what is out of focus near the eye.
const NEAR_BLUR: NativeReplacement = NativeReplacement {
    file: "3811b0734e389cd6.pc.dxil",
    dxil: rewritten!("3811b0734e389cd6"),
    banks: &[(PcCbvBank::ViewB1, (1, 3)), (PcCbvBank::DrawMaterialB3, (1, 2))],
    pass_words: &[title_word(2, 0)],
    picked: &[read((1, 0), inline(0)), store((1, 1), inline(1))],
    ..LUMINANCE_GRID
};

/// The lights that reach each tile of the picture.
const TILE_LIGHTS: NativeReplacement = NativeReplacement {
    file: "11eeb27c2d15980d.pc.dxil",
    dxil: rewritten!("11eeb27c2d15980d"),
    banks: &[(PcCbvBank::FrameB0, (0, 178))],
    picked: &[
        from(read((0, 24), inline(0)), inline(1)),
        from(read((0, 27), inline(3)), inline(4)),
        read((0, 35), inline(6)),
        read((1, 0), inline(7)),
        read((1, 1), pass(0)),
        read((1, 2), pass(1)),
        read((1, 3), pass(2)),
        store((1, 4), pass(3)),
    ],
    ..LUMINANCE_GRID
};

/// The brightest of each block of a picture.
const BLOCK_MAXIMUM: NativeReplacement = NativeReplacement {
    file: "5c6224a6bc3a4066.pc.dxil",
    dxil: rewritten!("5c6224a6bc3a4066"),
    banks: &[],
    picked: &[read((1, 0), inline(0)), store((1, 1), inline(1))],
    ..LUMINANCE_GRID
};

/// The computes written again by hand, by the title's hash.
pub(crate) static REWRITTEN: [(&str, NativeReplacement); 26] = [
    ("940c2635dc1312f4", THIN_GATHER),
    ("2dc364df5d3278b8", GATHER),
    ("34fb51b8a0312e82", LIGHT_RESOLVE),
    ("3b471c122be79b3e", PIECE_SORT),
    ("764ca63daec9c616", WALLED_PIECE_SORT),
    ("8bbcbda6008eaa37", march!("8bbcbda6008eaa37", &marched(AIR))),
    ("776d835da5ffa646", march!("776d835da5ffa646", &marched(AIR))),
    ("df3aef23e6df0b24", march!("df3aef23e6df0b24", &marched(AIR_WITH_SHEET))),
    ("b3077d23eaff71b8", march!("b3077d23eaff71b8", &marched(AIR_WITH_SHEET))),
    ("ede59e0c382bd4d9", march!("ede59e0c382bd4d9", &marched(AIR_WITH_SHEET))),
    ("fd46520032208bed", LUMINANCE_GRID),
    ("488b12f581b37bfc", UNCOVERED_PIXELS),
    ("2809db6c31de483d", RAY_BINS),
    ("9d1d228b02e56a96", LEFT_RAY_BINS),
    ("bad01f53f53248e5", LIGHTING_TILES),
    ("f1eff11f31566a6e", MERGE_SORT),
    ("9f017d9011377efa", PIECE_CULLING),
    ("87bf9e3f2bf2f052", WALLED_PIECE_CULLING),
    ("0452fc2d2e2fc4c3", LATE_PIECE_CULLING),
    ("ddff4833d895caf0", SEA_ROWS),
    ("811d22a5c9d794db", SEA_COLUMNS),
    ("7ddd1b511732d145", FOG_CELLS),
    ("d3e5b737ea7cc150", LIGHT_CELLS),
    ("3811b0734e389cd6", NEAR_BLUR),
    ("11eeb27c2d15980d", TILE_LIGHTS),
    ("5c6224a6bc3a4066", BLOCK_MAXIMUM),
];

impl NativeReplacement {
    pub(crate) fn expected_banks(&self) -> [PcCbvBankSource; PcCbvBank::COUNT] {
        let mut sources = [PcCbvBankSource::Unused; PcCbvBank::COUNT];
        for &(bank, (table_slot, entry_idx)) in self.banks {
            sources[bank.as_usize()] = PcCbvBankSource::TableCbv { table_slot, entry_idx };
        }
        if !self.pass_words.is_empty() {
            sources[PcCbvBank::PassB2.as_usize()] = PcCbvBankSource::PassUserData;
        }
        sources
    }

    pub(crate) fn expected_views(&self) -> impl Iterator<Item = (u8, View)> {
        let srvs = self.srvs.iter().zip(0u8..);
        let uavs = self.uavs.iter().zip(PC_STATIC_VIEW_SRVS as u8..);
        srvs.chain(uavs).map(|(&view, slot)| (slot, view))
    }

    pub(crate) fn check_interface(&self, shader: &PcCachedShader) -> Result<(), String> {
        if shader.cbv_bank_sources != self.expected_banks() {
            return Err("its constant banks come from other table entries".to_owned());
        }
        if !self.pass_words.is_empty() && shader.pass_cbv_words != self.pass_words {
            return Err("its words of the pass come from other root constants".to_owned());
        }
        if let Some(view) = self.picked.iter().find(|view| linked_pick(shader, view.entry) != Some(**view)) {
            return Err(format!("the view of its table entry {:?} is named elsewhere", view.entry));
        }
        let linked = shader.static_views.iter().map(|view| Some((view.slot, linked_view(shader, view)?)));
        if linked.eq(self.expected_views().map(Some)) {
            Ok(())
        } else {
            Err("its static views come from other table entries".to_owned())
        }
    }
}

fn linked_view(shader: &PcCachedShader, view: &larp_shader_abi::pc::PcStaticView) -> Option<View> {
    let source = shader.binding_sources.iter().find(|(id, _)| *id == view.semantic_id)?.1;
    let PcBindingSourceDesc::TableEntry { table_slot, entry_idx, is_sampler: false } = source else {
        return None;
    };
    if !view.raw {
        return Some(View::Image((table_slot, entry_idx)));
    }
    let bias = shader.pass_layout.metadata_for(shader.pc_stage, view.semantic_id, 0)?.raw_bias?;
    Some(View::Raw((table_slot, entry_idx), bias))
}

/// How the linked pass names the view of table entry `entry` in its own words.
fn linked_pick(shader: &PcCachedShader, entry: TableEntry) -> Option<Picked> {
    let (table_slot, entry_idx) = entry;
    let source = PcBindingSourceDesc::TableEntry { table_slot, entry_idx, is_sampler: false };
    let id = shader.binding_sources.iter().find(|(_, from)| *from == source)?.0;
    let mut linked = shader.pass_layout.bindings.iter().filter(|binding| binding.key.semantic_id == id);
    let binding = linked.next().filter(|binding| binding.stages.contains(&shader.pc_stage))?;
    let one = linked.next().is_none() && binding.key.array_element == 0;
    one.then_some(Picked { entry, access: binding.key.access, at: binding.location, bias: binding.metadata.raw_bias })
}

/// The program that takes the place of the translation of `hash`: what the replacements ask for there, else the title's
/// own written again.
pub(crate) fn candidate(hash: &str, stage: &str) -> Option<&'static NativeReplacement> {
    if super::skipped_by_env(hash) {
        return None;
    }
    if let Some(asked) = super::entry(hash, stage) {
        return (asked.path == std::path::Path::new(gi_steady::EMBEDDED_1M)).then_some(&STEADY);
    }
    let (_, again) = REWRITTEN.iter().find(|(title, _)| stage == "compute" && *title == hash)?;
    (crate::perf_flags::rewritten_shaders() && !super::switched_off()).then_some(again)
}

/// The programs seen so far, and the file of the one that took the translation's place.
static BINDS: Mutex<BTreeMap<String, Option<&'static str>>> = Mutex::new(BTreeMap::new());

fn name(hash: &str, stage: &str) -> String {
    format!("{hash}.{stage}")
}

pub(crate) fn record(hash: &str, stage: &str, bound: Option<&'static str>) {
    let mut binds = BINDS.lock().unwrap_or_else(|e| e.into_inner());
    let was = binds.entry(name(hash, stage)).or_default();
    *was = bound.or(*was);
}

pub(crate) fn bound_file(hash: &str, stage: &str) -> Option<&'static str> {
    BINDS.lock().unwrap_or_else(|e| e.into_inner()).get(&name(hash, stage)).copied().flatten()
}

pub(crate) fn names(bound: bool) -> Vec<String> {
    let binds = BINDS.lock().unwrap_or_else(|e| e.into_inner());
    binds.iter().filter(|(_, was)| was.is_some() == bound).map(|(name, _)| name.clone()).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::shader_cache::pc::{PcCacheError, decode_pc_shader};

    /// The records of `LARP_RECORDS_DIR`: each `<hash>*.fiche` holds the bytes of one as they lie in the shader cache,
    /// with any number of bytes behind it.
    pub(crate) fn records_of_a_cache() -> Vec<PcCachedShader> {
        let Some(dir) = std::env::var_os("LARP_RECORDS_DIR") else { return Vec::new() };
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).collect();
        files.sort();
        let read = |file: &std::path::PathBuf| {
            let bytes = std::fs::read(file).unwrap();
            let (mut short, mut long) = (0, bytes.len());
            loop {
                let len = short + (long - short) / 2;
                match decode_pc_shader(&bytes[..len], None) {
                    Ok(shader) => break shader,
                    Err(PcCacheError::Truncated) => short = len + 1,
                    Err(PcCacheError::TrailingBytes) => long = len,
                    // A count read past the end answers as a broken layout.
                    Err(PcCacheError::InvalidLayout(_)) if len < long => short = len + 1,
                    Err(why) => panic!("{}: {why}", file.display()),
                }
                assert!(short <= long, "{}: no length reads back", file.display());
            }
        };
        files.iter().filter(|f| f.extension().is_some_and(|e| e == "fiche")).map(read).collect()
    }

    #[test]
    #[ignore = "a tool: prints what a replacement must declare for records taken out of a shader cache"]
    fn the_interface_of_records_taken_out_of_the_cache() {
        let Some(dir) = std::env::var_os("LARP_RECORDS_DIR") else { return };
        let root = crate::pipeline::pc_root::universal_pc_root_blob();
        std::fs::write(std::path::Path::new(&dir).join("root.bin"), root).unwrap();
        for shader in records_of_a_cache() {
            println!("==== {:016x} {:?} wave {:?}", shader.shader_hash, shader.pc_stage, shader.wave_size);
            let layout = &shader.pass_layout;
            println!("inline {} pass words {}", layout.inline_count, layout.pass_id_block_dwords);
            for (span, source) in layout.cbv_banks.iter().zip(&shader.cbv_bank_sources) {
                if *source != PcCbvBankSource::Unused {
                    println!("bank {:?} at {} len {} {source:?} {:?}", span.bank, span.byte_offset, span.byte_len, span.promotion);
                }
            }
            for word in &shader.pass_cbv_words {
                println!("pass cbv {word:?}");
            }
            let source = |id| shader.binding_sources.iter().find(|(at, _)| *at == id).map(|(_, source)| *source);
            for binding in &layout.bindings {
                let key = binding.key;
                println!(
                    "binding {:x} {:?} {:?} {:?} {:?}x{} stride {} at {:?} meta {:?}",
                    key.semantic_id, source(key.semantic_id), key.access, key.shape, key.comp_type, key.comp_count, key.stride,
                    binding.location, binding.metadata
                );
            }
            for range in &layout.array_ranges {
                println!("range {:x} count {}", range.producer.semantic_id, range.count);
            }
            for view in &shader.static_views {
                println!("static {} raw {} {:x} {:?}", view.slot, view.raw, view.semantic_id, linked_view(&shader, view));
            }
            println!("raw least {:x?} zero tail {:x?}", shader.raw_srv_min, shader.raw_srv_zero_tail);
            println!("constant reads {:?} keyed {:?}", shader.constant_reads, shader.keyed_constant_reads);
        }
    }
}
