//! FSR frame generation on the real card without the title: a car that stays still on
//! screen (a chase camera) over a road that streams under it, and the generated picture
//! against the true one between the two frames. The fixes of [`crate::fgcar`] are read
//! once from the environment, so it is run with them and without to compare; with
//! `LARP_TEST_OUT` the pictures are written there.

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::*;

const PICTURE: [u32; 2] = [1920, 1080];
const RENDER: [u32; 2] = [960, 544];
const NEAR: f32 = 0.1;
const FAR: f32 = 5000.0;
/// The focal length over the picture's height; the camera is 1 above the road.
const FOCAL: f32 = 1.2;
const HORIZON: f32 = 0.4;
/// The car on screen: left, top, right, bottom.
const CAR: [f32; 4] = [0.42, 0.60, 0.58, 0.86];
/// Another car, coming the other way, where it is at time 0.
const TRAFFIC: [f32; 4] = [0.20, 0.55, 0.30, 0.68];
const FRAMES: u32 = 8;

struct Point {
    colour: [f32; 3],
    distance: f32,
    /// 0x42: a vehicle's body, 0x41: a person in one, 0x40: its other parts.
    stencil: u8,
    /// To where it was a frame before, in fractions of the screen.
    motion: [f32; 2],
}

fn noise(x: f32, y: f32) -> f32 {
    let cell = |x: i32, y: i32| {
        let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
        h ^= h >> 15;
        h = h.wrapping_mul(0xC2B2_AE3D);
        h ^= h >> 13;
        (h & 0xffff) as f32 / 65535.0
    };
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    mix(mix(cell(ix, iy), cell(ix + 1, iy), fx), mix(cell(ix, iy + 1), cell(ix + 1, iy + 1), fx), fy)
}

/// What a frame moves by: the road covered, and how far the camera's turn shifts all
/// but the car, in widths of the screen. And how rough the road and the grass are.
#[derive(Clone, Copy)]
struct Move {
    speed: f32,
    pan: f32,
    grain: f32,
}

/// What the screen shows at `u`, `v` at `time` (in frames).
fn scene([u, v]: [f32; 2], time: f32, Move { speed, pan, grain: rough }: Move) -> Point {
    if u >= CAR[0] && u < CAR[2] && v >= CAR[1] && v < CAR[3] {
        let (x, y) = ((u - CAR[0]) / (CAR[2] - CAR[0]), (v - CAR[1]) / (CAR[3] - CAR[1]));
        let (colour, stencil) = if y > 0.1 && y < 0.4 && x > 0.15 && x < 0.85 {
            if (x - 0.35).hypot((y - 0.3) * 0.7) < 0.08 { ([0.3, 0.2, 0.15], 0x41) } else { ([0.05, 0.07, 0.1], 0x40) }
        } else if y > 0.5 && y < 0.65 && !(0.2..0.8).contains(&x) {
            ([1.0, 0.5, 0.4], 0x40)
        } else {
            ([0.75, 0.08 + 0.1 * y, 0.08], 0x42)
        };
        // Its back leans away, and its left mirror stands well before it.
        let distance = if x < 0.04 && (0.35..0.45).contains(&y) { 2.2 } else { 2.5 + 0.8 * (1.0 - y) };
        return Point { colour, distance, stencil, motion: [0.0; 2] };
    }
    let on_screen = u;
    let u = u + pan * time;
    let near = 1.0 + 0.04 * time;
    let (left, top) = (0.5 + (TRAFFIC[0] - 0.5) * near, HORIZON + (TRAFFIC[1] - HORIZON) * near);
    let (x, y) = ((u - left) / ((TRAFFIC[2] - TRAFFIC[0]) * near), (v - top) / ((TRAFFIC[3] - TRAFFIC[1]) * near));
    if (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y) {
        let back = (near - 0.04) / near - 1.0;
        let motion = [(u - 0.5) * back + pan, (v - HORIZON) * back];
        return Point { colour: [0.1, 0.2 + 0.3 * y, 0.7], distance: 4.3 / near, stencil: 0x42, motion };
    }
    if v <= HORIZON + 0.004 {
        return Point { colour: [0.45, 0.6, 0.8 + 0.2 * v], distance: FAR, stencil: 0, motion: [pan, 0.0] };
    }
    let aspect = PICTURE[0] as f32 / PICTURE[1] as f32;
    let distance = FOCAL / (v - HORIZON);
    let across = (u - 0.5) * aspect * distance / FOCAL;
    let along = distance + time * speed;
    let grain = (noise(across * 12.0, along * 12.0) - 0.5) * (6.0 / distance).min(1.0) * rough;
    let mut colour = if across.abs() > 3.0 {
        [0.2 + 0.25 * grain, 0.4 + 0.4 * grain, 0.15 + 0.2 * grain]
    } else {
        [0.35 + 0.4 * grain; 3]
    };
    if (across.abs() - 0.9).abs() < 0.06 && (along / 3.0).rem_euclid(1.0) < 0.4 {
        colour = [0.9, 0.9, 0.85];
    }
    // The car's shadow, which stays with the car while the road moves.
    if on_screen >= CAR[0] - 0.01 && on_screen < CAR[2] + 0.04 && v >= CAR[3] - 0.10 && v < CAR[3] + 0.03 {
        colour = colour.map(|c| c * 0.4);
    }
    let before = distance + speed;
    let motion = [(u - 0.5) * (distance / before - 1.0) + pan, HORIZON + FOCAL / before - v];
    Point { colour, distance, stencil: 0, motion }
}

fn centre(x: u32, y: u32, size: [u32; 2]) -> [f32; 2] {
    [(x as f32 + 0.5) / size[0] as f32, (y as f32 + 0.5) / size[1] as f32]
}

fn picture_at(time: f32, by: Move) -> Vec<[u8; 4]> {
    (0..PICTURE[1])
        .flat_map(|y| (0..PICTURE[0]).map(move |x| (x, y)))
        .map(|(x, y)| {
            let [r, g, b] = scene(centre(x, y, PICTURE), time, by).colour.map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            [r, g, b, 255]
        })
        .collect()
}

/// `x` as a half float, below its normal range as 0.
pub(super) fn half(x: f32) -> u16 {
    let bits = x.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    if x.abs() < 6.2e-5 { sign } else { sign | (((bits & 0x7fff_ffff) + 0x1000 - 0x3800_0000) >> 13) as u16 }
}

fn unhalf(h: u16) -> f32 {
    let magnitude = u32::from(h & 0x7fff);
    let x = if magnitude < 0x400 { magnitude as f32 * 2f32.powi(-24) } else { f32::from_bits((magnitude << 13) + 0x3800_0000) };
    if h & 0x8000 != 0 { -x } else { x }
}

pub(super) fn buffer(host: &Host, kind: D3D12_HEAP_TYPE, size: u64) -> (ID3D12Resource, *mut u8) {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let state = if kind == D3D12_HEAP_TYPE_UPLOAD { D3D12_RESOURCE_STATE_GENERIC_READ } else { D3D12_RESOURCE_STATE_COPY_DEST };
    let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    let mut at = std::ptr::null_mut();
    // SAFETY: plain creation; the mapping lives as long as the buffer.
    unsafe {
        host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).expect("a buffer");
        let made = made.expect("a buffer");
        made.Map(0, None, Some(&mut at)).expect("a mapped buffer");
        (made, at.cast())
    }
}

/// A texture and the mapped buffer its planes go through, in or out.
pub(super) struct Through {
    pub(super) texture: ID3D12Resource,
    rest: D3D12_RESOURCE_STATES,
    buffer: ID3D12Resource,
    at: *mut u8,
    planes: Vec<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>,
}

impl Through {
    pub(super) fn new(host: &Host, kind: D3D12_HEAP_TYPE, texture: ID3D12Resource, rest: D3D12_RESOURCE_STATES, planes: u32) -> Through {
        let mut layouts = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); planes as usize];
        let mut total = 0;
        // SAFETY: a live texture; `planes` layouts are written.
        unsafe {
            let desc = texture.GetDesc();
            host.device.GetCopyableFootprints(&desc, 0, planes, 0, Some(layouts.as_mut_ptr()), None, None, Some(&mut total));
        }
        let (buffer, at) = buffer(host, kind, total);
        Through { texture, rest, buffer, at, planes: layouts }
    }

    pub(super) fn input(host: &Host, size: [u32; 2], format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS, planes: u32) -> Through {
        let made = texture(&texture_desc(size, format, flags), INPUT_REST).expect("an input");
        Through::new(host, D3D12_HEAP_TYPE_UPLOAD, made, INPUT_REST, planes)
    }

    fn texel(&self, plane: usize, x: u32, y: u32, bytes: usize) -> *mut u8 {
        let layout = &self.planes[plane];
        let at = layout.Offset as usize + y as usize * layout.Footprint.RowPitch as usize + x as usize * bytes;
        // SAFETY: inside the mapped buffer.
        unsafe { self.at.add(at) }
    }

    pub(super) fn write<const N: usize>(&self, plane: usize, texels: &[[u8; N]]) {
        let [w, h] = [self.planes[plane].Footprint.Width, self.planes[plane].Footprint.Height];
        assert_eq!(texels.len(), (w * h) as usize);
        for (y, row) in texels.chunks_exact(w as usize).enumerate() {
            // SAFETY: a row of the plane in the mapped buffer.
            unsafe { std::ptr::copy_nonoverlapping(row.as_ptr().cast(), self.texel(plane, 0, y as u32, N), row.len() * N) };
        }
    }

    pub(super) fn read<const N: usize>(&self) -> Vec<[u8; N]> {
        let [w, h] = [self.planes[0].Footprint.Width, self.planes[0].Footprint.Height];
        // SAFETY: a texel of the mapped buffer, after the list has run.
        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| unsafe { self.texel(0, x, y, N).cast::<[u8; N]>().read() }).collect()
    }

    pub(super) fn copy(&self, list: &ID3D12GraphicsCommandList, out: bool) {
        let during = if out { D3D12_RESOURCE_STATE_COPY_SOURCE } else { D3D12_RESOURCE_STATE_COPY_DEST };
        // SAFETY: an open list and live resources, the texture in its state of rest.
        unsafe {
            list.ResourceBarrier(&[transition(&self.texture, self.rest, during)]);
            for (plane, layout) in self.planes.iter().enumerate() {
                let texture = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&self.texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: plane as u32 },
                };
                let buffer = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&self.buffer),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *layout },
                };
                let (to, from) = if out { (&buffer, &texture) } else { (&texture, &buffer) };
                list.CopyTextureRegion(to, 0, 0, 0, from, None);
            }
            list.ResourceBarrier(&[transition(&self.texture, during, self.rest)]);
        }
    }
}

fn texture_desc(size: [u32; 2], format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    }
}

fn write_bmp(path: &std::path::Path, texels: &[[u8; 4]]) {
    let [w, h] = PICTURE;
    let size = 54 + w * h * 3;
    let mut out = b"BM".to_vec();
    for word in [size, 0, 54, 40, w, h, 1 | (24 << 16), 0, w * h * 3, 2835, 2835, 0, 0] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    for row in texels.chunks_exact(w as usize).rev() {
        out.extend(row.iter().flat_map(|&[r, g, b, _]| [b, g, r]));
    }
    std::fs::write(path, out).expect("a picture written");
}

/// The mean difference per channel, in 255ths, over the texels `keep` takes.
fn difference(a: &[[u8; 4]], b: &[[u8; 4]], keep: impl Fn([f32; 2]) -> bool) -> f64 {
    let (mut sum, mut count) = (0u64, 0u64);
    for (i, (a, b)) in a.iter().zip(b).enumerate() {
        let i = i as u32;
        if keep(centre(i % PICTURE[0], i / PICTURE[0], PICTURE)) {
            sum += (0..3).map(|c| u64::from(a[c].abs_diff(b[c]))).sum::<u64>();
            count += 3;
        }
    }
    sum as f64 / count.max(1) as f64
}

/// A tick behind each dispatch AMD's runtime records (`LARP_TEST_PASSES=1`), by replacing
/// the command lists' `Dispatch`; this test process's alone.
mod passes {
    use std::ffi::c_void;
    use std::mem::ManuallyDrop;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::core::Interface;
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

    type Dispatch = unsafe extern "system" fn(*mut c_void, u32, u32, u32);
    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    static QUERIES: AtomicUsize = AtomicUsize::new(0);
    /// Thread groups of the dispatches of the list being recorded; `None` between lists.
    pub(super) static GROUPS: Mutex<Option<Vec<[u32; 3]>>> = Mutex::new(None);
    pub(super) const FIRST: u32 = 3;
    pub(super) const MOST: usize = 120;

    unsafe extern "system" fn dispatch(this: *mut c_void, x: u32, y: u32, z: u32) {
        // SAFETY: the call as it was made; the list and the query heap live through it.
        unsafe {
            let original: Dispatch = std::mem::transmute(ORIGINAL.load(Relaxed));
            original(this, x, y, z);
            if let Some(groups) = GROUPS.lock().unwrap().as_mut().filter(|g| g.len() < MOST) {
                let list = ManuallyDrop::new(ID3D12GraphicsCommandList::from_raw(this));
                let queries = ManuallyDrop::new(ID3D12QueryHeap::from_raw(QUERIES.load(Relaxed) as *mut c_void));
                list.EndQuery(&*queries, D3D12_QUERY_TYPE_TIMESTAMP, FIRST + groups.len() as u32);
                groups.push([x, y, z]);
            }
        }
    }

    pub(super) fn watch(list: &ID3D12GraphicsCommandList, queries: &ID3D12QueryHeap) {
        QUERIES.store(queries.as_raw() as usize, Relaxed);
        // SAFETY: an interface pointer points at its method table's address; one aligned
        // store of a function of the entry's type.
        unsafe {
            let table = *(list.as_raw() as *const *mut ID3D12GraphicsCommandList_Vtbl);
            if (*table).Dispatch as usize == dispatch as usize {
                return;
            }
            let mut old = 0;
            assert!(VirtualProtect(table.cast(), size_of::<ID3D12GraphicsCommandList_Vtbl>(), PAGE_READWRITE, &mut old) != 0);
            ORIGINAL.store((*table).Dispatch as usize, Relaxed);
            std::ptr::write_volatile(&raw mut (*table).Dispatch, dispatch);
            VirtualProtect(table.cast(), size_of::<ID3D12GraphicsCommandList_Vtbl>(), old, &mut old);
        }
    }
}

#[test]
#[ignore = "requires a GPU and AMD's frame generation DLLs (LARP_FSR_PATH); LARP_FG_* choose the fixes"]
fn a_still_car_leaves_no_trail_on_the_road() {
    const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
    let asked = |name: &str, or: f32| std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(or);
    let by = Move { speed: asked("LARP_TEST_SPEED", 0.35), pan: asked("LARP_TEST_PAN", 0.0), grain: asked("LARP_TEST_GRAIN", 1.0) };
    let host = crate::host::host().expect("a D3D12 device");
    let layer = host.device.cast::<ID3D12InfoQueue>().is_ok();
    assert_eq!(layer, larp_core::switch::on("LARP_D3D12_DEBUG"), "the debug layer");
    eprintln!("{}", crate::ffx::prepare(crate::ffx::Library::Amd).expect("AMD's runtime"));
    let flags = crate::fsrfg::flags(true, false, false, FORMAT);
    let context = crate::fsrfg::Context::make(crate::ffx::Library::Amd, PICTURE, FORMAT, RENDER, flags).expect("a context");
    let wanted = crate::fgcar::wanted();
    eprintln!("FSR {}, wanted {wanted:?}, swapped {:?}", context.provider, context.patched);
    assert_eq!((context.patched.disocclusion, context.patched.interpolation), (wanted.car, wanted.fixes()));

    let picture = Through::input(host, PICTURE, FORMAT, D3D12_RESOURCE_FLAG_NONE, 1);
    let depth = Through::input(host, RENDER, DXGI_FORMAT_R32G8X24_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, 2);
    let vectors = Through::input(host, RENDER, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE, 1);
    let output_desc = texture_desc(PICTURE, FORMAT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
    let output = texture(&output_desc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS).expect("an output");
    let output = Through::new(host, D3D12_HEAP_TYPE_READBACK, output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, 1);
    let inputs = Inputs {
        copies: Arc::new(InputCopies { depth: depth.texture.clone(), vectors: vectors.texture.clone(), made_for: [(0, 0, 0); 2] }),
        render: RENDER,
        vectors_size: RENDER,
        vectors_scale: [1.0, 1.0],
        jitter: [0.0; 2],
        reset: false,
        planes: [NEAR, FAR],
        fov: 2.0 * (0.5 / FOCAL).atan(),
        depth_inverted: true,
        vectors_jittered: false,
        vectors_at_output: false,
        camera: None,
        synced_view: None,
        late_input: None,
    };
    const STOPS: usize = 3 + passes::MOST;
    let (times, times_at) = buffer(host, D3D12_HEAP_TYPE_READBACK, 8 * STOPS as u64);
    let mut queries: Option<ID3D12QueryHeap> = None;
    let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: STOPS as u32, NodeMask: 0 };
    // SAFETY: plain creation.
    unsafe { host.device.CreateQueryHeap(&desc, &mut queries) }.expect("a query heap");
    let queries = queries.expect("a query heap");
    // SAFETY: as above.
    let fence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let mut own = own_list(host).expect("a list");
    let mut car = None;
    let mut field_out: Option<Through> = None;
    let mut fields = Vec::new();
    let mut milliseconds = Vec::new();
    let by_pass = larp_core::switch::on("LARP_TEST_PASSES");
    // By dispatch: its thread groups, and the ticks each run of it took.
    let mut each: Vec<([u32; 3], Vec<u64>)> = Vec::new();

    // The pictures first; then the last frame again and again, for the card's time.
    for frame in 0..FRAMES + 200 {
        if frame < FRAMES {
            picture.write(0, &picture_at(frame as f32, by));
            let points: Vec<Point> = (0..RENDER[1])
                .flat_map(|y| (0..RENDER[0]).map(move |x| centre(x, y, RENDER)))
                .map(|at| scene(at, frame as f32, by))
                .collect();
            let nearness = |d: f32| NEAR * (FAR - d) / (d * (FAR - NEAR));
            depth.write(0, &points.iter().map(|p| nearness(p.distance).to_le_bytes()).collect::<Vec<_>>());
            depth.write(1, &points.iter().map(|p| [p.stencil]).collect::<Vec<_>>());
            let packed = |p: &Point| {
                let [x, y] = std::array::from_fn(|i| half(p.motion[i] * RENDER[i] as f32).to_le_bytes());
                [x[0], x[1], y[0], y[1]]
            };
            vectors.write(0, &points.iter().map(packed).collect::<Vec<_>>());
        }
        let mut old = None;
        let mut table = None;
        let ran: Vec<[u32; 3]>;
        // SAFETY: the list's last run has finished (waited for below); every texture is in
        // its state of rest and left there.
        unsafe {
            own.allocator.Reset().expect("the allocator");
            own.list.Reset(&own.allocator, None).expect("the list");
            let list = &own.list;
            if by_pass {
                // Open: a closed list has another table.
                passes::watch(list, &queries);
            }
            for input in [&picture, &depth, &vectors] {
                input.copy(list, false);
            }
            list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            let distortion = if context.patched.disocclusion {
                let shadow = context.patched.interpolation && crate::fgcar::shadow_on();
                let field = car_field(&mut car, &mut old, &mut table, list, &inputs, frame == 0, shadow);
                assert!(field.is_some(), "no car mask");
                field
            } else {
                None
            };
            list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            let given = crate::fsrfg::Frame {
                swap_chain: std::ptr::null_mut(),
                depth: &depth.texture,
                vectors: &vectors.texture,
                picture: &picture.texture,
                output: &output.texture,
                size: PICTURE,
                format: FORMAT,
                render: RENDER,
                jitter: inputs.jitter,
                vectors_scale: inputs.vectors_scale,
                planes: inputs.planes,
                fov: inputs.fov,
                frame_ms: 37.0,
                reset: frame == 0,
                position: [0.0; 3],
                up: [0.0, 1.0, 0.0],
                right: [1.0, 0.0, 0.0],
                forward: [0.0, 0.0, 1.0],
                hudless: None,
                distortion,
            };
            *passes::GROUPS.lock().unwrap() = by_pass.then(Vec::new);
            context.generate(list, &given).expect("a generation");
            ran = passes::GROUPS.lock().unwrap().take().unwrap_or_default();
            list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 2);
            list.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, 3 + ran.len() as u32, &times, 0);
            if frame < FRAMES {
                output.copy(list, true);
                if let Some(field) = distortion {
                    field_out
                        .get_or_insert_with(|| Through::new(host, D3D12_HEAP_TYPE_READBACK, field.clone(), INPUT_REST, 1))
                        .copy(list, true);
                }
            }
            own.list.Close().expect("a closed list");
            own.sent += 1;
            assert!(matches!(host.run_own(&own.list, &fence, own.sent), crate::host::OwnRun::Submitted));
            fence.SetEventOnCompletion(own.sent, windows::Win32::Foundation::HANDLE::default()).expect("the list has run");
            host.device.GetDeviceRemovedReason().expect("the device is alive");
        }
        // With LARP_D3D12_DEBUG=1.
        assert_eq!(host.log_messages(), None, "the debug layer's (frame {frame})");
        drop(table);
        if frame < FRAMES {
            fields.extend(field_out.as_ref().map(Through::read::<4>));
        }
        if frame + 1 == FRAMES {
            if let Some(folder) = std::env::var_os("LARP_TEST_OUT").map(std::path::PathBuf::from) {
                write_bmp(&folder.join("before.bmp"), &picture_at(frame as f32 - 1.0, by));
                write_bmp(&folder.join("after.bmp"), &picture_at(frame as f32, by));
            }
            check(&output.read(), &fields, &picture_at(frame as f32 - 0.5, by));
        } else if frame >= FRAMES + 100 {
            // SAFETY: as many resolved ticks as were asked for, and room for the rest.
            let ticks = unsafe { times_at.cast::<[u64; STOPS]>().read() };
            milliseconds.push([ticks[1] - ticks[0], ticks[2] - ticks[1]]);
            each.resize_with(ran.len(), Default::default);
            let mut before = ticks[1];
            for (i, groups) in ran.into_iter().enumerate() {
                each[i].0 = groups;
                each[i].1.push(ticks[3 + i].saturating_sub(before));
                before = ticks[3 + i];
            }
        }
    }
    // SAFETY: a plain query of a live queue.
    let frequency = host.with_queue(crate::queues::GRAPHICS, |q| unsafe { q.GetTimestampFrequency() }).expect("a frequency");
    let median = |i: usize| {
        let mut all: Vec<u64> = milliseconds.iter().map(|m| m[i]).collect();
        all.sort_unstable();
        all[all.len() / 2] as f64 * 1000.0 / frequency as f64
    };
    eprintln!("card time, median: marks {:.3} ms, generation {:.3} ms", median(0), median(1));
    for (i, (groups, ticks)) in each.iter_mut().enumerate() {
        ticks.sort_unstable();
        eprintln!("pass {i:2} of {groups:?} groups: {:6.1} us", ticks[ticks.len() / 2] as f64 * 1e6 / frequency as f64);
    }
}

fn check(made: &[[u8; 4]], fields: &[Vec<[u8; 4]>], truth: &[[u8; 4]]) {
    let within = |[u, v]: [f32; 2], sides: f32, above: f32, below: f32| {
        u >= CAR[0] - sides && u < CAR[2] + sides && v >= CAR[1] - above && v < CAR[3] + below
    };
    let car = |at| within(at, 0.0, 0.0, 0.0);
    let around = |at| within(at, 0.06, 0.05, 0.12) && !car(at);
    let edge = |[u, v]: [f32; 2]| v > HORIZON && (u.min(1.0 - u) < 0.03 || v > 0.95);
    eprintln!(
        "difference with the true picture (0 to 255): around the car {:.2}, the car {:.2}, the screen's edges {:.2}, all {:.2}",
        difference(made, truth, around),
        difference(made, truth, car),
        difference(made, truth, edge),
        difference(made, truth, |_| true)
    );
    if let Some(folder) = std::env::var_os("LARP_TEST_OUT").map(std::path::PathBuf::from) {
        write_bmp(&folder.join("made.bmp"), made);
        write_bmp(&folder.join("truth.bmp"), truth);
        std::fs::write(folder.join("fields.bin"), fields.concat().as_flattened()).expect("the fields written");
    }
    let Some(field) = fields.last() else { return };
    // In render pixels: 0.49 on the car, 0 far from it.
    let (mut marked, mut car_texels, mut strays) = (0u32, 0u32, 0u32);
    for (i, texel) in field.iter().enumerate().skip(RENDER[0] as usize) {
        let i = i as u32;
        let at = centre(i % RENDER[0], i / RENDER[0], RENDER);
        let x = unhalf(u16::from_le_bytes([texel[0], texel[1]])) * RENDER[0].max(RENDER[1]) as f32;
        if car(at) {
            car_texels += 1;
            marked += u32::from(x > 0.47);
        } else if x > 0.47 && !within(at, 0.005, 0.01, 0.01) {
            strays += 1;
        }
    }
    eprintln!("marks: {marked} of the car's {car_texels} texels, {strays} away from it");
    // All of it but the mirror, which stands before the rest.
    assert!(marked * 100 > car_texels * 99 && strays == 0);
}
