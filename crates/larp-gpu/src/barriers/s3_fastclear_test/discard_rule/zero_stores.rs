//! The zeros of shared textures that only shaders write, cleared in through unordered
//! views (`LARP_ZERO_STORES`), on the card: every texel of every subresource, and the
//! same of the copies they stand in for.

use super::super::super::{LAYOUT_DIRECT_UNORDERED_ACCESS, flush};
use super::*;
use crate::perf_flags::{ZERO_STORES, with_forced};

const DEBUGGED: [(&str, Option<&str>); 4] =
    [("LARP_ALIAS_SHARE", Some("1")), ("LARP_DISCARD_ZERO", None), ("LARP_ZERO_STORES", None), ("LARP_D3D12_DEBUG", Some("1"))];
const DIRECT_UAV_STATE: (u32, u32, u32) = (UAV_STATE.0, UAV_STATE.1, LAYOUT_DIRECT_UNORDERED_ACCESS);

/// A title texture of the pool: at most the 256 KiB its sibling writes over.
struct Shape {
    format: i32,
    size: [u32; 3],
    mips: u16,
    dimension: D3D12_RESOURCE_DIMENSION,
    /// Whether it has views its zeros are cleared in through.
    stored: bool,
}

const fn flat(format: i32, width: u32, height: u32) -> Shape {
    Shape { format, size: [width, height, 1], mips: 1, dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D, stored: true }
}

const SHAPES: [Shape; 31] = [
    flat(2, 128, 64),   // R32G32B32A32_FLOAT
    flat(3, 128, 64),   // R32G32B32A32_UINT
    flat(9, 128, 128),  // R16G16B16A16_TYPELESS
    flat(10, 160, 90),  // R16G16B16A16_FLOAT
    flat(11, 128, 128), // R16G16B16A16_UNORM
    flat(16, 128, 128), // R32G32_FLOAT
    flat(23, 256, 128), // R10G10B10A2_TYPELESS
    flat(24, 256, 128), // R10G10B10A2_UNORM
    flat(26, 240, 135), // R11G11B10_FLOAT
    flat(27, 256, 128), // R8G8B8A8_TYPELESS
    flat(28, 256, 256), // R8G8B8A8_UNORM
    flat(33, 256, 128), // R16G16_TYPELESS
    flat(34, 256, 128), // R16G16_FLOAT
    flat(39, 256, 128), // R32_TYPELESS
    flat(41, 256, 128), // R32_FLOAT
    flat(42, 256, 128), // R32_UINT
    flat(48, 256, 256), // R8G8_TYPELESS
    flat(49, 256, 256), // R8G8_UNORM
    flat(53, 256, 256), // R16_TYPELESS
    flat(54, 256, 256), // R16_FLOAT
    flat(56, 256, 256), // R16_UNORM
    flat(57, 256, 256), // R16_UINT
    flat(60, 256, 256), // R8_TYPELESS
    flat(61, 480, 270), // R8_UNORM
    flat(62, 256, 256), // R8_UINT
    flat(87, 256, 128), // B8G8R8A8_UNORM
    // Several mips, slices and depths.
    Shape { mips: 8, ..flat(10, 128, 128) },
    Shape { size: [128, 128, 4], ..flat(28, 0, 0) },
    Shape { size: [128, 64, 6], mips: 4, ..flat(34, 0, 0) },
    Shape { size: [64, 64, 16], dimension: D3D12_RESOURCE_DIMENSION_TEXTURE3D, ..flat(41, 0, 0) },
    Shape { size: [64, 32, 16], mips: 3, dimension: D3D12_RESOURCE_DIMENSION_TEXTURE3D, ..flat(10, 0, 0) },
];

impl Shape {
    fn object(&self, address: usize) -> IUnknown {
        let desc = D3D12_RESOURCE_DESC1 {
            Dimension: self.dimension,
            Width: u64::from(self.size[0]),
            Height: self.size[1],
            DepthOrArraySize: self.size[2] as u16,
            MipLevels: self.mips,
            Format: DXGI_FORMAT(self.format),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: UAV_ONLY,
            ..Default::default()
        };
        let mut raw = null();
        let made = resource::create_at_address(
            std::ptr::without_provenance::<u8>(8).cast(),
            address as u64,
            from_ref(&desc).cast(),
            LAYOUT_UNDEFINED,
            null(),
            &resource::PAGEABLE_IIDS[0],
            &mut raw,
        );
        assert_eq!(made, S_OK, "{}", self.name());
        unsafe { IUnknown::from_raw(raw.cast_mut().cast()) }
    }

    fn name(&self) -> String {
        format!("format {} {:?} of {} mips", self.format, self.size, self.mips)
    }
}

/// The texels of each subresource of `tex`, in `state`: its rows without what lies
/// between them in a buffer.
fn texels(host: &Host, tex: &AliasTex, state: (u32, u32, u32)) -> Vec<Vec<u8>> {
    let desc = unsafe { tex.1.texture.GetDesc() };
    let slices = if desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { desc.DepthOrArraySize };
    let count = usize::from(desc.MipLevels) * usize::from(slices);
    let mut placed = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); count];
    let (mut rows, mut row_bytes, mut total) = (vec![0u32; count], vec![0u64; count], 0u64);
    unsafe {
        host.device.GetCopyableFootprints(
            &desc,
            0,
            count as u32,
            0,
            Some(placed.as_mut_ptr()),
            Some(rows.as_mut_ptr()),
            Some(row_bytes.as_mut_ptr()),
            Some(&mut total),
        );
    }
    let buffer =
        create_buffer(&host.device, D3D12_HEAP_TYPE_READBACK, total, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    on_host(host, |list| {
        title_barrier(list, tex.entry(state, COPY_FROM, 0));
        flush(list);
        for (at, placed) in placed.iter().enumerate() {
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: unsafe { std::mem::transmute_copy(&buffer) },
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *placed },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: unsafe { std::mem::transmute_copy(&tex.1.texture) },
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: at as u32 },
            };
            unsafe { list.list().CopyTextureRegion(&to, 0, 0, 0, &from, None) };
        }
    });
    let mut data = null_mut();
    unsafe { buffer.Map(0, None, Some(&mut data)) }.expect("map");
    let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), total as usize) };
    let read = placed
        .iter()
        .zip(rows.iter().zip(&row_bytes))
        .map(|(placed, (&rows, &row))| {
            let (pitch, depth) = (placed.Footprint.RowPitch as usize, placed.Footprint.Depth as usize);
            (0..rows as usize * depth)
                .flat_map(|at| &bytes[placed.Offset as usize + at * pitch..][..row as usize])
                .copied()
                .collect()
        })
        .collect();
    unsafe { buffer.Unmap(0, None) };
    read
}

/// Bytes that are not zero, of all there are.
fn left(read: &[Vec<u8>]) -> [usize; 2] {
    [read.iter().flatten().filter(|&&byte| byte != 0).count(), read.iter().map(Vec::len).sum()]
}

#[test]
#[ignore = "requires D3D12 enhanced barriers"]
fn shared_textures_of_every_shape_read_zero_cleared_or_copied() {
    crate::cardmem::isolated_gpu_test_env(
        concat!(module_path!(), "::shared_textures_of_every_shape_read_zero_cleared_or_copied"),
        None,
        &DEBUGGED,
        || {
            larp_core::logging::init();
            let host = host().expect("D3D12 host with enhanced barriers");
            static ERROR: AtomicI32 = AtomicI32::new(-1);
            let callback = Callback::listen(host, &ERROR);
            println!("debug layer: {}", callback.is_some());
            let base = shared_pool();
            let rgba = DXGI_FORMAT_R8G8B8A8_UNORM;
            let states = [UAV_STATE, SRV_STATE, DIRECT_UAV_STATE];
            // The two halves share their memory, every way of one shape a place of its own.
            assert!(SHAPES.len() * STRIDE / 4 <= HALF);
            let objects: Vec<_> = SHAPES
                .iter()
                .enumerate()
                .map(|(i, shape)| {
                    let at = base + i * (STRIDE / 4);
                    (shape, i, shape.object(at), title_object(at + HALF, rgba, UAV_ONLY))
                })
                .collect();
            let mut wrong = Vec::new();
            for (shape, i, subject, sibling) in objects {
                let (subject, sibling) = (hosted(subject), hosted(sibling));
                assert!(subject.1.pooled() && sibling.1.pooled(), "{}", shape.name());
                println!("{}", shape.name());
                for (stores, state) in [true, false].into_iter().flat_map(|on| states.map(|state| (on, state))) {
                    let name = format!("{} to layout {} stores {stores}", shape.name(), state.2);
                    // What the zeros are to go over is seen without them.
                    write(host, &sibling, &sentinel(0x5500_0000 + i as u32));
                    take_into_use(host, Queue::Direct, &subject, UAV_STATE, 0);
                    let [dirty, all] = left(&texels(host, &subject, UAV_STATE));
                    if dirty * 2 < all {
                        wrong.push(format!("{name}: only {dirty} of {all} bytes were written over"));
                    }
                    write(host, &sibling, &sentinel(0x6600_0000 + i as u32));
                    let before = counts();
                    let copied = subject.1.cached_zero_copy_plan().is_some();
                    with_forced(ZERO_STORES, stores, || take_into_use(host, Queue::Direct, &subject, state, DISCARD));
                    if counts()[0] != before[0] + 1 {
                        wrong.push(format!("{name}: not given zeros"));
                    }
                    if stores && shape.stored == subject.1.cached_zero_copy_plan().is_some() && !copied {
                        wrong.push(format!("{name}: given its zeros the other way"));
                    }
                    let [dirty, all] = left(&texels(host, &subject, state));
                    if dirty != 0 {
                        wrong.push(format!("{name}: {dirty} of {all} bytes are not zero"));
                    }
                }
                assert!(subject.1.cached_zero_copy_plan().is_some(), "{}: the copies ran as well", shape.name());
            }
            assert_eq!(wrong, Vec::<String>::new());
            callback.iter().for_each(Callback::assert_clean);
            assert_eq!(host.log_messages(), None);
        },
    );
}

/// One call that takes a target, textures only shaders write, one of them on to its
/// readers, and a part of another into use.
#[test]
#[ignore = "requires D3D12 enhanced barriers"]
fn one_call_gives_targets_whole_textures_and_parts_their_zeros() {
    crate::cardmem::isolated_gpu_test_env(
        concat!(module_path!(), "::one_call_gives_targets_whole_textures_and_parts_their_zeros"),
        None,
        &DEBUGGED,
        || {
            let host = host().expect("D3D12 host with enhanced barriers");
            static ERROR: AtomicI32 = AtomicI32::new(-1);
            let callback = Callback::listen(host, &ERROR);
            let base = shared_pool();
            let rgba = DXGI_FORMAT_R8G8B8A8_UNORM;
            let layers = Shape { size: [128, 128, 4], ..flat(28, 0, 0) };
            let made = [
                title_object(base, rgba, TARGET),
                title_object(base + STRIDE, rgba, UAV_ONLY),
                title_object(base + 2 * STRIDE, rgba, UAV_ONLY),
                layers.object(base + 3 * STRIDE),
            ];
            let siblings: [IUnknown; 4] = std::array::from_fn(|i| title_object(base + HALF + i * STRIDE, rgba, UAV_ONLY));
            let [target, stored, chained, parts] = made.map(hosted);
            let siblings = siblings.map(hosted);
            for stores in [true, false] {
                take_into_use(host, Queue::Direct, &parts, UAV_STATE, 0);
                siblings.iter().enumerate().for_each(|(i, sibling)| write(host, sibling, &sentinel(0x7700_0000 + i as u32)));
                let mut some = parts.entry(NOTHING, UAV_STATE, DISCARD);
                // Mip 0 of slices 1 and 2.
                some.sub = [0, 1, 1, 2, 0, 1];
                let entries = [
                    target.entry(NOTHING, SRV_STATE, DISCARD),
                    stored.entry(NOTHING, UAV_STATE, DISCARD),
                    chained.entry(NOTHING, UAV_STATE, DISCARD),
                    some,
                    chained.entry(UAV_STATE, SRV_STATE, 0),
                ];
                let before = counts();
                with_forced(ZERO_STORES, stores, || {
                    on_host(host, |list| {
                        let group = Group { kind: GROUP_TEXTURE, count: entries.len() as u32, records: entries.as_ptr().cast() };
                        title_groups(list, 1, from_ref(&group).cast());
                        let left = list.pass_state_left();
                        let took = crate::host::PassLeft::TookHeap;
                        assert_eq!(left == took, stores, "{left:?}: the next bind sets the title's heaps again");
                    });
                });
                assert_eq!(counts()[0], before[0] + 4);
                assert_eq!(stored.1.cached_zero_copy_plan().is_some(), !stores);
                assert!(parts.1.cached_zero_copy_plan().is_some(), "a part of the slices is copied into");
                for (name, tex, state) in
                    [("target", &target, SRV_STATE), ("stored", &stored, UAV_STATE), ("chained", &chained, SRV_STATE)]
                {
                    assert_eq!(left(&texels(host, tex, state))[0], 0, "{name}, stores {stores}");
                }
                let each = texels(host, &parts, UAV_STATE);
                let dirty = each.iter().map(|slice| slice.iter().any(|&byte| byte != 0)).collect::<Vec<_>>();
                assert_eq!(dirty, [true, false, false, true], "only the slices taken, stores {stores}");
            }
            callback.iter().for_each(Callback::assert_clean);
            assert_eq!(host.log_messages(), None);
        },
    );
}
