//! The car's mark each frame and the distortion field made of it (`mask.hlsl`,
//! compiled by `build.rs`), from our copies of the frame's depth, stencil and
//! motion vectors.

use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::transition;

/// `mask.hlsl` by its PASS number.
macro_rules! pass {
    ($($number:literal)*) => { [$(include_bytes!(concat!(env!("OUT_DIR"), "/mask-", $number, ".dxil"))),*] };
}
static CODE: [&[u8]; 11] = pass!(0 1 2 3 4 5 6 7 8 9 10);

/// The shader's PASS numbers.
const NEAREST: usize = 0;
const MARK: usize = 1;
const ROWS: usize = 2;
const COLUMNS: usize = 3;
const FIELD: usize = 4;
const BOX: usize = 5;
const UNDER: usize = 6;
/// [`ROWS`] and [`COLUMNS`] for lines of at most [`SHORT`] pixels.
const SHORT_ROWS: usize = 7;
const SHORT_COLUMNS: usize = 8;
const ABOVE: usize = 9;
const SHORT_ABOVE: usize = 10;
const SHORT: u32 = 1024;

/// Rounds of spreading the mark along rows, then columns.
const SPREADS: usize = 4;
/// The longest line a spread takes (1024 threads of 4 pixels).
const LONGEST: u32 = 4096;

/// t0-t3: stencil, motion, depth, previous mark; u0-u4: mark, field, facts, groups, above.
const TABLE: u32 = 9;
const SRVS: u32 = 4;
/// The tables of the heap. A frame takes a free one; it is free again once the
/// list that names it has run ([`Table`]).
const TABLES: u32 = 32;

/// Stencil: any vehicle part, and a vehicle's body (`stencil & BODY_MASK == BODY`).
const VEHICLE_STENCIL: u32 = 0x40;
const BODY_MASK: u32 = 0x43;
const BODY: u32 = 0x42;

const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;

/// The bytes of the passes' `Facts`: 256 of single words, then a word a line, for
/// [`LONGEST`] columns and as many rows.
const FACTS: u64 = 256 + 2 * 4 * LONGEST as u64;
/// Of `Groups3`: the thread groups of UNDER, FIELD and ABOVE.
const GROUPS: u64 = 36;
const FIELD_GROUPS: u64 = 12;
const ABOVE_GROUPS: u64 = 24;

/// Where the seeds are looked for, as in `mask.hlsl` (`Anchor`, `AnchorReach`).
const ANCHOR: [f32; 2] = [0.5, 0.75];
const ANCHOR_REACH: f32 = 0.15;

/// The first pixel of NEAREST and MARK, and their thread groups: every pixel whose
/// centre is within [`ANCHOR_REACH`] of [`ANCHOR`], and one more on each side.
fn around_anchor(size: [u32; 2]) -> ([u32; 2], [u32; 2]) {
    let reach = ANCHOR_REACH * size[1] as f32;
    let from: [u32; 2] = std::array::from_fn(|i| (ANCHOR[i] * size[i] as f32 - reach - 1.5).floor().max(0.0) as u32);
    let to: [u32; 2] = std::array::from_fn(|i| ((ANCHOR[i] * size[i] as f32 + reach + 0.5).ceil() as u32).min(size[i].saturating_sub(1)));
    (from, std::array::from_fn(|i| (to[i].saturating_sub(from[i]) + 1).div_ceil(8)))
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Settings {
    render: [u32; 2],
    vectors_size: [u32; 2],
    motion_scale: [f32; 2],
    stencil_bits: u32,
    seed_mask: u32,
    seed_value: u32,
    depth_inverted: u32,
    before_valid: u32,
    unit: f32,
    zone_unit: f32,
    shadow_zone: u32,
    zoom: f32,
    stamp: u32,
    stamp_before: u32,
    round: u32,
    origin: [u32; 2],
}
const SETTINGS: u32 = (size_of::<Settings>() / 4) as u32;
const _: () = assert!(size_of::<Settings>() == 80);
/// `round`'s place in them.
const ROUND: u32 = (std::mem::offset_of!(Settings, round) / 4) as u32;
/// From a frame's `stamp` to the next one's: more than its spreads.
const STAMPS: u32 = 16;
const _: () = assert!(2 * SPREADS as u32 + 1 < STAMPS);

struct Shared {
    root: ID3D12RootSignature,
    pipelines: Vec<ID3D12PipelineState>,
    /// Thread groups from a buffer.
    indirect: ID3D12CommandSignature,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    tables: Tables,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Shared {}
// SAFETY: as above.
unsafe impl Sync for Shared {}

fn shared(device: &ID3D12Device) -> Result<&'static Shared, String> {
    static SHARED: OnceLock<Result<Shared, String>> = OnceLock::new();
    SHARED.get_or_init(|| Shared::new(device)).as_ref().map_err(Clone::clone)
}

impl Shared {
    fn new(device: &ID3D12Device) -> Result<Shared, String> {
        let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: count,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: at,
        };
        let ranges = [
            range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, SRVS, 0),
            range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, TABLE - SRVS, SRVS),
        ];
        let params = [
            crate::host::root_param_constants(0, SETTINGS),
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let root = crate::host::root_signature_from_params(device, &params)
            .map_err(|e| format!("its root signature ({e})"))?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        // SAFETY: plain creation.
        let views: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: TABLE * TABLES,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }
        .map_err(|e| format!("its heap ({e})"))?;
        let mut pipelines = Vec::with_capacity(CODE.len());
        for (pass, code) in CODE.iter().enumerate() {
            // SAFETY: the description points at the live code and root signature through the call.
            let pso = unsafe {
                device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })
            }
            .map_err(|e| format!("its pass {pass}'s pipeline ({e})"))?;
            pipelines.push(pso);
        }
        let argument = D3D12_INDIRECT_ARGUMENT_DESC { Type: D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH, ..Default::default() };
        let mut indirect: Option<ID3D12CommandSignature> = None;
        // SAFETY: the description points at a live argument through the call.
        unsafe {
            device.CreateCommandSignature(
                &D3D12_COMMAND_SIGNATURE_DESC {
                    ByteStride: size_of::<D3D12_DISPATCH_ARGUMENTS>() as u32,
                    NumArgumentDescs: 1,
                    pArgumentDescs: &argument,
                    NodeMask: 0,
                },
                None,
                &mut indirect,
            )
        }
        .map_err(|e| format!("its command signature ({e})"))?;
        let indirect = indirect.ok_or("its command signature")?;
        // SAFETY: plain queries of a live heap and device.
        unsafe {
            Ok(Shared {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                root,
                pipelines,
                indirect,
                tables: Tables::new(TABLES, TABLE),
            })
        }
    }
}

/// The heap's tables that no list in flight names, by their first descriptor.
/// Nothing here needs a device, so the bookkeeping is tested on its own.
struct Tables {
    free: Mutex<Vec<u32>>,
}

impl Tables {
    /// `count` tables of `size` descriptors each, all free.
    fn new(count: u32, size: u32) -> Tables {
        Tables { free: Mutex::new((0..count).rev().map(|t| t * size).collect()) }
    }

    /// A free table, or `None` while every one is named by a list in flight.
    fn take(&'static self) -> Option<Table> {
        let mut free = self.free.lock().unwrap_or_else(|e| e.into_inner());
        free.pop().map(|slot| Table { slot, home: self })
    }
}

/// A table of the heap, taken from the free ones and given back when dropped.
/// The caller keeps it until the list it was recorded into has run: in
/// `dlssfg`, with the rest of what that list names, until our fence passes it.
pub(crate) struct Table {
    slot: u32,
    home: &'static Tables,
}

impl Drop for Table {
    fn drop(&mut self) {
        self.home.free.lock().unwrap_or_else(|e| e.into_inner()).push(self.slot);
    }
}

/// The depth and stencil plane formats of a depth texture with a stencil.
fn plane_views(format: DXGI_FORMAT) -> Option<(DXGI_FORMAT, DXGI_FORMAT)> {
    match format {
        DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => {
            Some((DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS, DXGI_FORMAT_X32_TYPELESS_G8X24_UINT))
        }
        DXGI_FORMAT_R24G8_TYPELESS | DXGI_FORMAT_D24_UNORM_S8_UINT => {
            Some((DXGI_FORMAT_R24_UNORM_X8_TYPELESS, DXGI_FORMAT_X24_TYPELESS_G8_UINT))
        }
        _ => None,
    }
}

fn motion_view(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    match format {
        DXGI_FORMAT_R16G16_TYPELESS | DXGI_FORMAT_R16G16_FLOAT => Some(DXGI_FORMAT_R16G16_FLOAT),
        DXGI_FORMAT_R32G32_TYPELESS | DXGI_FORMAT_R32G32_FLOAT => Some(DXGI_FORMAT_R32G32_FLOAT),
        _ => None,
    }
}

/// One frame's inputs, in [`REST`].
pub(crate) struct Inputs<'a> {
    pub depth: &'a ID3D12Resource,
    pub vectors: &'a ID3D12Resource,
    pub render: [u32; 2],
    pub vectors_size: [u32; 2],
    pub vectors_scale: [f32; 2],
    pub depth_inverted: bool,
    pub reset: bool,
    /// Also mark the zone where the car's shadow can fall.
    pub shadow: bool,
    /// Vertical field of view, in radians.
    pub fov: f32,
}

fn sane_fov(fov: f32) -> bool {
    fov > 0.01 && fov < 3.1
}

/// The screen-space scale of things still against the camera when the field
/// of view goes from `before` (sane) to `now`, within 10%.
fn zoom(before: f32, now: f32) -> f32 {
    if !sane_fov(now) {
        return 1.0;
    }
    ((before / 2.0).tan() / (now / 2.0).tan()).clamp(0.9, 1.1)
}

pub(crate) struct Mask {
    size: [u32; 2],
    /// This frame's and the previous frame's, by turns; `next` is written next.
    marks: [ID3D12Resource; 2],
    next: usize,
    before_valid: bool,
    fov_before: Option<f32>,
    /// What marks a pixel this frame ([`STAMPS`] more than the frame before).
    stamp: u32,
    /// What the passes tell each other, and where the last ones run: buffers, which rest
    /// in the common state (each list takes them out of it by using them).
    facts: ID3D12Resource,
    groups: ID3D12Resource,
    /// The marked row above each pixel by the car, resting in unordered access.
    above: ID3D12Resource,
    field: ID3D12Resource,
}

// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Mask {}

fn texture(size: [u32; 2], format: DXGI_FORMAT, state: D3D12_RESOURCE_STATES, what: &str) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0].max(1)),
        Height: size[1].max(1),
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    // Committed, so zeroed.
    crate::dlssfg::texture(&desc, state).ok_or_else(|| format!("{what} could not be made"))
}

fn buffer(size: u64, what: &str) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    // Committed, so zeroed.
    crate::dlssfg::texture(&desc, D3D12_RESOURCE_STATE_COMMON).ok_or_else(|| format!("{what} could not be made"))
}

impl Mask {
    pub(crate) fn new(size: [u32; 2]) -> Result<Mask, String> {
        let host = crate::host::host().ok_or("no host device")?;
        shared(&host.device)?;
        if size[0] > LONGEST || size[1] > LONGEST {
            return Err(format!("render size {}x{} is past the spread's {LONGEST}", size[0], size[1]));
        }
        Ok(Mask {
            size,
            marks: [
                texture(size, DXGI_FORMAT_R32_UINT, REST, "a mark")?,
                texture(size, DXGI_FORMAT_R32_UINT, REST, "a mark")?,
            ],
            next: 0,
            before_valid: false,
            fov_before: None,
            stamp: 0,
            facts: buffer(FACTS, "the passes' facts")?,
            groups: buffer(GROUPS, "the last passes' groups")?,
            above: texture(size, DXGI_FORMAT_R32_UINT, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, "the marks above")?,
            field: texture(size, DXGI_FORMAT_R16G16_FLOAT, REST, "the distortion field")?,
        })
    }

    pub(crate) fn size(&self) -> [u32; 2] {
        self.size
    }

    /// Records this frame's mark into `list`; returns the field, left in [`REST`],
    /// and the table the list names, to be kept until the list has run.
    pub(crate) fn record(&mut self, list: &ID3D12GraphicsCommandList, f: &Inputs) -> Result<(&ID3D12Resource, Table), String> {
        self.record_with(list, f, |_| {})
    }

    /// [`Mask::record`], `after` called behind each pass (its number), for the tests' clock.
    pub(crate) fn record_with(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        f: &Inputs,
        mut after: impl FnMut(usize),
    ) -> Result<(&ID3D12Resource, Table), String> {
        let host = crate::host::host().ok_or("no host device")?;
        let device = &host.device;
        let shared = shared(device)?;
        if f.render != self.size {
            return Err(format!("the frame's render size {:?} is not the mark's {:?}", f.render, self.size));
        }
        // SAFETY: live resources.
        let (depth_desc, vectors_desc) = unsafe { (f.depth.GetDesc(), f.vectors.GetDesc()) };
        let (depth_format, stencil_format) = plane_views(depth_desc.Format)
            .ok_or_else(|| format!("the depth (format {}) has no stencil", depth_desc.Format.0))?;
        let motion_format =
            motion_view(vectors_desc.Format).ok_or_else(|| format!("motion vectors of format {}", vectors_desc.Format.0))?;
        if depth_desc.Width < u64::from(f.render[0]) || depth_desc.Height < f.render[1] {
            return Err("the depth is smaller than the render size".to_owned());
        }
        if vectors_desc.Width < u64::from(f.vectors_size[0]) || vectors_desc.Height < f.vectors_size[1] {
            return Err("the motion vectors are smaller than their size in use".to_owned());
        }
        if f.reset {
            self.before_valid = false;
            self.fov_before = None;
        }
        let zoom = self.fov_before.map_or(1.0, |before| zoom(before, f.fov));
        self.fov_before = sane_fov(f.fov).then_some(f.fov);
        let write = self.next;
        let before = 1 - write;
        // (Past its end, 268 million frames on, it starts over; 0 marks nothing.)
        let stamp_before = self.stamp;
        self.stamp = self.stamp.checked_add(STAMPS).filter(|s| *s < u32::MAX - STAMPS).unwrap_or(STAMPS);
        let (origin, seeds) = around_anchor(self.size);
        let settings = Settings {
            render: f.render,
            vectors_size: [f.vectors_size[0].max(1), f.vectors_size[1].max(1)],
            motion_scale: f.vectors_scale.map(|v| if v == 0.0 { 1.0 } else { v }),
            stencil_bits: VEHICLE_STENCIL,
            seed_mask: BODY_MASK,
            seed_value: BODY,
            depth_inverted: u32::from(f.depth_inverted),
            before_valid: u32::from(self.before_valid),
            unit: super::field_unit(f.render),
            zone_unit: super::zone_unit(f.render),
            shadow_zone: u32::from(f.shadow),
            zoom,
            stamp: self.stamp,
            stamp_before,
            round: 0,
            origin,
        };

        let held = shared.tables.take().ok_or("every descriptor table is still named by a list in flight")?;
        let slot = held.slot;
        let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: shared.cpu + ((slot + at) * shared.step) as usize };
        let table = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: shared.gpu + u64::from(slot * shared.step) };
        let srv = |resource: &ID3D12Resource, format: DXGI_FORMAT, plane: u32, at: u32| {
            let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, PlaneSlice: plane, ..Default::default() },
                },
            };
            // SAFETY: a live resource and a slot of our heap.
            unsafe { device.CreateShaderResourceView(resource, Some(&desc), cpu(at)) };
        };
        let uav = |resource: &ID3D12Resource, format: DXGI_FORMAT, at: u32| {
            let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
            };
            // SAFETY: a live resource and a slot of our heap.
            unsafe { device.CreateUnorderedAccessView(resource, None::<&ID3D12Resource>, Some(&desc), cpu(at)) };
        };
        let raw = |resource: &ID3D12Resource, bytes: u64, at: u32| {
            let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_R32_TYPELESS,
                ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_UAV { NumElements: (bytes / 4) as u32, Flags: D3D12_BUFFER_UAV_FLAG_RAW, ..Default::default() },
                },
            };
            // SAFETY: a live resource and a slot of our heap.
            unsafe { device.CreateUnorderedAccessView(resource, None::<&ID3D12Resource>, Some(&desc), cpu(at)) };
        };
        srv(f.depth, stencil_format, 1, 0);
        srv(f.vectors, motion_format, 0, 1);
        srv(f.depth, depth_format, 0, 2);
        srv(&self.marks[before], DXGI_FORMAT_R32_UINT, 0, 3);
        uav(&self.marks[write], DXGI_FORMAT_R32_UINT, 4);
        uav(&self.field, DXGI_FORMAT_R16G16_FLOAT, 5);
        raw(&self.facts, FACTS, 6);
        raw(&self.groups, GROUPS, 7);
        uav(&self.above, DXGI_FORMAT_R32_UINT, 8);

        let all_uav = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
        let rows = if self.size[0] <= SHORT { SHORT_ROWS } else { ROWS };
        let (columns, above) = if self.size[1] <= SHORT { (SHORT_COLUMNS, SHORT_ABOVE) } else { (COLUMNS, ABOVE) };
        // SAFETY: an open list; every resource is in its resting state, left
        // there, and kept by the caller until the list has run.
        unsafe {
            list.ResourceBarrier(&[
                transition(&self.marks[write], REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
                transition(&self.field, REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
            ]);
            list.SetDescriptorHeaps(&[Some(shared.views.clone())]);
            list.SetComputeRootSignature(&shared.root);
            list.SetComputeRoot32BitConstants(0, SETTINGS, (&raw const settings).cast(), 0);
            list.SetComputeRootDescriptorTable(1, table);
            let mut dispatch = |pass: usize, x: u32, y: u32| {
                list.SetPipelineState(&shared.pipelines[pass]);
                list.Dispatch(x, y, 1);
                after(pass);
                list.ResourceBarrier(std::slice::from_ref(&all_uav));
            };
            dispatch(NEAREST, seeds[0], seeds[1]);
            dispatch(MARK, seeds[0], seeds[1]);
            for round in 0..SPREADS as u32 {
                list.SetComputeRoot32BitConstant(0, 2 * round, ROUND);
                dispatch(rows, self.size[1], 1);
                list.SetComputeRoot32BitConstant(0, 2 * round + 1, ROUND);
                dispatch(columns, self.size[0], 1);
            }
            dispatch(BOX, 1, 1);
            list.ResourceBarrier(&[transition(
                &self.groups,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT,
            )]);
            for (pass, at) in [(UNDER, 0), (above, ABOVE_GROUPS), (FIELD, FIELD_GROUPS)] {
                list.SetPipelineState(&shared.pipelines[pass]);
                list.ExecuteIndirect(&shared.indirect, 1, &self.groups, at, None::<&ID3D12Resource>, 0);
                after(pass);
                list.ResourceBarrier(std::slice::from_ref(&all_uav));
            }
            list.ResourceBarrier(&[
                transition(&self.marks[write], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST),
                transition(&self.field, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST),
            ]);
        }
        self.next = before;
        self.before_valid = true;
        Ok((&self.field, held))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> &'static Tables {
        Box::leak(Box::new(Tables::new(TABLES, TABLE)))
    }

    fn take_all(tables: &'static Tables) -> Vec<Table> {
        (0..TABLES).map(|_| tables.take().expect("a free table")).collect()
    }

    /// The groups of NEAREST and MARK hold every pixel a seed may be at, on the screen.
    #[test]
    fn every_seed_is_in_the_first_passes_groups() {
        for size in [[960, 544], [1284, 724], [640, 360], [1920, 1080], [2560, 1080], [37, 21], [8, 8]] {
            let (from, groups) = around_anchor(size);
            for y in 0..size[1] {
                for x in 0..size[0] {
                    let across = (x as f32 + 0.5 - ANCHOR[0] * size[0] as f32, y as f32 + 0.5 - ANCHOR[1] * size[1] as f32);
                    if across.0.hypot(across.1) <= ANCHOR_REACH * size[1] as f32 {
                        for (p, i) in [(x, 0), (y, 1)] {
                            assert!(p >= from[i] && p < from[i] + groups[i] * 8, "{size:?}: {x} {y} outside {from:?} {groups:?}");
                        }
                    }
                }
            }
        }
        assert_eq!(around_anchor([960, 544]), ([396, 324], [21, 21]));
    }

    /// Every table can be taken, each once, and then none is left.
    #[test]
    fn every_table_is_taken_once_then_none() {
        let tables = tables();
        let held = take_all(tables);
        let mut slots: Vec<u32> = held.iter().map(|t| t.slot).collect();
        slots.sort_unstable();
        assert_eq!(slots, (0..TABLES).map(|t| t * TABLE).collect::<Vec<_>>());
        assert!(tables.take().is_none());
    }

    /// Dropping a table frees exactly that one.
    #[test]
    fn a_dropped_table_is_the_one_freed() {
        let tables = tables();
        let mut held = take_all(tables);
        let dropped = held.remove(5);
        let slot = dropped.slot;
        drop(dropped);
        let again = tables.take().expect("the dropped table");
        assert_eq!(again.slot, slot);
        assert!(tables.take().is_none());
    }

    /// A table kept with a list in flight is not free until our fence passes
    /// that list and `dlssfg` lets go of what it named.
    #[test]
    fn a_table_in_flight_is_freed_only_when_its_fence_passes() {
        let tables = tables();
        let mut held = take_all(tables);
        let in_flight = held.pop().expect("a table");
        let slot = in_flight.slot;
        let mut retiring: Vec<(u64, u64, Box<dyn std::any::Any + Send>)> = vec![(7, 0, Box::new(in_flight))];
        crate::dlssfg::release_finished(&mut retiring, 6, 0);
        assert_eq!(retiring.len(), 1);
        assert!(tables.take().is_none());
        crate::dlssfg::release_finished(&mut retiring, 7, 0);
        assert!(retiring.is_empty());
        assert_eq!(tables.take().map(|t| t.slot), Some(slot));
    }
}
