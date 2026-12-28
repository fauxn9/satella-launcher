//! Texture bytes by way of the card's memory (`crate::texcarry`), on the real card: what the
//! sends ahead of a submission leave in textures, by the copy queue and without it.

use super::*;
use crate::mips::Op;
use crate::perf_flags::{TEXTURES_ON_COPY_QUEUE, with_forced};
use crate::queues::GRAPHICS;
use crate::texevents::{Hosted, ObjectUpload};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_BC7_UNORM, DXGI_FORMAT_R8_UNORM};

type Copies = Vec<(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>;

fn texture(host: &Host, format: DXGI_FORMAT, [width, height]: [u32; 2], levels: u16, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: levels,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a texture");
    made.expect("a texture")
}

/// The footprints of levels `levels` of `texture`, the first at `at`, and the end of the last.
fn footprints(host: &Host, texture: &ID3D12Resource, levels: std::ops::Range<u32>, at: u64) -> (Copies, u64) {
    let desc = unsafe { texture.GetDesc() };
    let count = levels.len();
    let mut found = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); count];
    let mut bytes = 0;
    unsafe {
        host.device.GetCopyableFootprints(&desc, levels.start, count as u32, at, Some(found.as_mut_ptr()), None, None, Some(&mut bytes));
    }
    (levels.zip(found).collect(), at + bytes)
}

/// Upload memory with a pattern of its own from `at` to `end`.
fn patterned(host: &Host, at: u64, end: u64, seed: u8) -> Arc<PooledUpload> {
    let upload = take_pooled_upload_arc(host, crate::hostmem::Pool::Upload, end, "carry test").expect("upload memory");
    let bytes = unsafe { std::slice::from_raw_parts_mut(upload.data(), end as usize) };
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = if (i as u64) < at { 0xEE } else { (i as u8).wrapping_mul(31) ^ (i >> 9) as u8 ^ seed };
    }
    upload
}

/// What the graphics queue reads in every level of `texture`, which rests in `state`, behind what
/// it was sent: rows without their padding.
fn read(host: &Host, texture: &ID3D12Resource, state: D3D12_RESOURCE_STATES) -> Vec<Vec<u8>> {
    let desc = unsafe { texture.GetDesc() };
    let levels = u32::from(desc.MipLevels);
    let mut found = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); levels as usize];
    let (mut rows, mut row_bytes, mut bytes) = (vec![0u32; levels as usize], vec![0u64; levels as usize], 0);
    unsafe {
        host.device.GetCopyableFootprints(
            &desc,
            0,
            levels,
            0,
            Some(found.as_mut_ptr()),
            Some(rows.as_mut_ptr()),
            Some(row_bytes.as_mut_ptr()),
            Some(&mut bytes),
        );
        let buffer = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let mut back: Option<ID3D12Resource> = None;
        host.device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &buffer, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut back)
            .expect("read-back memory");
        let back = back.expect("read-back memory");
        let allocator: ID3D12CommandAllocator =
            host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("CreateCommandAllocator");
        let list: ID3D12GraphicsCommandList = host
            .device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None::<&ID3D12PipelineState>)
            .expect("CreateCommandList");
        list.ResourceBarrier(&[transition(texture, state, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        for (level, footprint) in found.iter().enumerate() {
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&back),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *footprint },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: level as u32 },
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        }
        list.ResourceBarrier(&[transition(texture, D3D12_RESOURCE_STATE_COPY_SOURCE, state)]);
        list.Close().expect("close");
        let done: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("CreateFence");
        host.with_queue(GRAPHICS, |q| {
            q.ExecuteCommandLists(&[Some(list.cast().expect("cast"))]);
            q.Signal(&done, 1).expect("Signal");
        });
        let event = CreateEventW(None, false, false, None).expect("CreateEventW");
        done.SetEventOnCompletion(1, event).expect("SetEventOnCompletion");
        let waited = WaitForSingleObject(event, 10_000);
        let _ = CloseHandle(event);
        assert_eq!(waited, WAIT_OBJECT_0, "the graphics queue never finished");
        host.device.GetDeviceRemovedReason().expect("device removed");
        let mut data = std::ptr::null_mut();
        back.Map(0, None, Some(&mut data)).expect("Map");
        let data = std::slice::from_raw_parts(data as *const u8, bytes as usize);
        (0..levels as usize)
            .map(|l| {
                let (pitch, first) = (found[l].Footprint.RowPitch as usize, found[l].Offset as usize);
                (0..rows[l] as usize).flat_map(|row| &data[first + row * pitch..][..row_bytes[l] as usize]).copied().collect()
            })
            .collect()
    }
}

/// The same bytes of level `level` of `texture`, in the upload memory they were given in.
fn given(host: &Host, texture: &ID3D12Resource, copies: &Copies, level: u32, upload: &PooledUpload) -> Vec<u8> {
    let desc = unsafe { texture.GetDesc() };
    let (mut rows, mut row_bytes) = (0u32, 0u64);
    unsafe { host.device.GetCopyableFootprints(&desc, level, 1, 0, None, Some(&mut rows), Some(&mut row_bytes), None) };
    let footprint = copies.iter().find(|c| c.0 == level).expect("the level was given").1;
    let data = upload.data() as *const u8;
    (0..rows as usize)
        .flat_map(|row| {
            let at = footprint.Offset as usize + row * footprint.Footprint.RowPitch as usize;
            unsafe { std::slice::from_raw_parts(data.add(at), row_bytes as usize) }.iter().copied()
        })
        .collect()
}

/// Runs `sends` as submission number `n`'s sends ahead of its lists, those lists' own part left
/// out, and says the submission finished once `then` is over.
fn submission<R>(host: &Host, sends: impl FnOnce(u64, &mut Vec<Option<ID3D12CommandList>>), then: impl FnOnce() -> R) -> R {
    let _submitted = host.submitted.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(started(), finished(), "run this test alone");
    let number = STARTED.fetch_add(1, Ordering::AcqRel) + 1;
    let mut batch = Vec::new();
    sends(number, &mut batch);
    let mut stages = slow_submit::Stages::begin(false, 0);
    host.send_submission_textures(&mut stages, number, false, GRAPHICS, &mut batch, &mut Vec::new());
    assert!(batch.is_empty(), "the lists were sent");
    let result = then();
    FINISHED.store(number, Ordering::Release);
    bury(number);
    result
}

fn copies_done(host: &Host, wait: Duration) -> bool {
    let value = host.copy_sent.load(Ordering::Acquire);
    let until = Instant::now() + wait;
    while unsafe { host.copy_fence.GetCompletedValue() } < value {
        if Instant::now() > until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

fn carried() -> u64 {
    COPY_COUNTS[2 * CopyClass::Textures as usize].load(Ordering::Relaxed)
}

/// With `LARP_D3D12_DEBUG=1`, where the D3D12 has its debug layer: that it had no error to name.
fn no_error_named(host: &Host) {
    println!("debug layer: {}", if host.messages.is_some() { "on" } else { "off" });
    assert_eq!(host.log_messages(), None);
}

/// Runs the test `name` of this module in a process of its own; `false` in that process.
fn elsewhere(name: &str) -> bool {
    const CHILD: &str = "LARP_TEST_CARRY_CHILD";
    if std::env::var_os(CHILD).is_some() {
        return false;
    }
    let status = std::process::Command::new(std::env::current_exe().expect("the test program"))
        .args(["--exact", &format!("host::carry_tests::{name}"), "--test-threads=1", "--nocapture"])
        .env(CHILD, "1")
        .status()
        .expect("the test's process");
    assert!(status.success());
    true
}

/// A movie's planes and a texture of blocks with three levels, cut from one buffer.
fn planes_and_levels(host: &Host, on: bool, seed: u8) -> [Vec<Vec<u8>>; 3] {
    let common = D3D12_RESOURCE_STATE_COMMON;
    let shapes = [(DXGI_FORMAT_R8_UNORM, [1920, 1080], 1), (DXGI_FORMAT_R8_UNORM, [960, 540], 1), (DXGI_FORMAT_BC7_UNORM, [500, 300], 3)];
    let textures = shapes.map(|(format, size, levels)| texture(host, format, size, levels, common));
    // The first alone in its buffer, a little way in; the others one behind the other.
    let (first, first_end) = footprints(host, &textures[0], 0..1, 1536);
    let (second, second_end) = footprints(host, &textures[1], 0..1, 512);
    let (third, third_end) = footprints(host, &textures[2], 0..3, second_end.next_multiple_of(512));
    let alone = patterned(host, 1536, first_end, seed);
    let shared = patterned(host, 512, third_end, seed ^ 0x5A);
    let uploads = [(alone, first), (shared.clone(), second), (shared, third)];
    let before = carried();
    let read = with_forced(TEXTURES_ON_COPY_QUEUE, on, || {
        submission(
            host,
            |number, batch| {
                crate::texevents::queue_objects_for_test(
                    textures
                        .iter()
                        .zip(&uploads)
                        .map(|(texture, (buffer, copies))| ObjectUpload {
                            host: Arc::new(crate::resource::HostTexture::new_for_test(texture.clone(), crate::barriers::LAYOUT_COMMON)),
                            buffer: buffer.clone(),
                            copies: copies.clone(),
                        })
                        .collect(),
                );
                host.object_send(number, batch);
                assert_eq!(batch.len(), 1);
            },
            || textures.each_ref().map(|t| read(host, t, common)),
        )
    });
    assert_eq!(carried() > before, on, "by the copy queue: {on}");
    for ((texture, (buffer, copies)), read) in textures.iter().zip(&uploads).zip(&read) {
        for (level, read) in read.iter().enumerate() {
            assert!(*read == given(host, texture, copies, level as u32, buffer), "level {level}, by the copy queue: {on}");
        }
    }
    read
}

#[test]
fn texture_objects_hold_the_bytes_given_by_either_queue() {
    if elsewhere("texture_objects_hold_the_bytes_given_by_either_queue") {
        return;
    }
    let Some(host) = host() else { return };
    // More rounds than the ring holds at once: its places are given again.
    for seed in 0..12u8 {
        assert!(planes_and_levels(host, true, seed) == planes_and_levels(host, false, seed), "seed {seed}");
    }
    no_error_named(host);
}

#[test]
fn texture_bytes_cross_the_bus_while_the_graphics_queue_is_busy() {
    if elsewhere("texture_bytes_cross_the_bus_while_the_graphics_queue_is_busy") {
        return;
    }
    let Some(host) = host() else { return };
    let common = D3D12_RESOURCE_STATE_COMMON;
    let plane = texture(host, DXGI_FORMAT_R8_UNORM, [1920, 1080], 1, common);
    let copy = Arc::new(crate::resource::HostTexture::new_for_test(plane.clone(), crate::barriers::LAYOUT_COMMON));
    let (copies, end) = footprints(host, &plane, 0..1, 0);
    let pictures = [0x11, 0x77].map(|seed| patterned(host, 0, end, seed));
    let send = |number, batch: &mut Vec<_>, buffer: &Arc<PooledUpload>| {
        let upload = ObjectUpload { host: copy.clone(), buffer: buffer.clone(), copies: copies.clone() };
        crate::texevents::queue_objects_for_test(vec![upload]);
        host.object_send(number, batch);
    };
    with_forced(TEXTURES_ON_COPY_QUEUE, true, || {
        submission(host, |number, batch| send(number, batch, &pictures[0]), || {
            assert!(read(host, &plane, common)[0] == given(host, &plane, &copies, 0, &pictures[0]));
        });
        // The graphics queue stands still, with a read of the first picture ahead of the second.
        let gate = wait_test_support::QueueGate::new(host, GRAPHICS, Duration::from_secs(10));
        submission(host, |number, batch| send(number, batch, &pictures[1]), || {
            assert!(copies_done(host, Duration::from_secs(5)), "the copy queue waited for the graphics queue");
            assert!(gate.is_closed());
            drop(gate);
            assert!(read(host, &plane, common)[0] == given(host, &plane, &copies, 0, &pictures[1]));
        });
    });
    no_error_named(host);
}

#[test]
fn a_burst_of_streamed_levels_is_the_same_by_either_queue() {
    if elsewhere("a_burst_of_streamed_levels_is_the_same_by_either_queue") {
        return;
    }
    let Some(host) = host() else { return };
    let rest = crate::texevents::shader_read();
    let made = |size, levels| texture(host, DXGI_FORMAT_BC7_UNORM, size, levels, D3D12_RESOURCE_STATE_COPY_DEST);
    let mut seen: Vec<Vec<Vec<Vec<u8>>>> = Vec::new();
    for on in [true, false] {
        let before = carried();
        // Each texture's smaller levels go up into one of their own; a texture with a level more
        // takes them from there and its first level from the PC, as a streamed texture grows.
        // Thirty of them are more than the ring holds: the last go up as before.
        let pairs: Vec<_> = (0..30).map(|_| (made([512, 512], 3), made([1024, 1024], 4))).collect();
        let mut ops = Vec::new();
        for (i, (small, large)) in pairs.iter().enumerate() {
            let (old, new) = (Hosted::around_for_test(small.clone(), rest), Hosted::around_for_test(large.clone(), rest));
            let mut up = |texture: &ID3D12Resource, into: &Arc<Hosted>, levels, seed| {
                let (copies, end) = footprints(host, texture, levels, 0);
                let buffer = patterned(host, 0, end, seed);
                ops.push(Op::Upload { into: into.clone(), buffer, copies, direct_guard: None });
            };
            up(small, &old, 0..3, i as u8);
            up(large, &new, 0..1, 0x80 | i as u8);
            ops.push(Op::Copy { from: old, into: new, subresources: vec![(0, 1), (1, 2), (2, 3)] });
        }
        crate::mips::publish_for_test(ops);
        seen.push(with_forced(TEXTURES_ON_COPY_QUEUE, on, || {
            submission(host, |_, _| {}, || {
                pairs.iter().flat_map(|(small, large)| [read(host, small, rest), read(host, large, rest)]).collect()
            })
        }));
        let carried = carried() - before;
        assert!(if on { (10..60).contains(&carried) } else { carried == 0 }, "{carried} of 60 uploads by the copy queue: {on}");
    }
    assert!(seen[0] == seen[1]);
    for pair in seen[0].chunks(2) {
        assert!(pair[0][..] == pair[1][1..], "the levels kept are the smaller texture's");
    }
    assert!(seen[0][1][0] != seen[0][3][0], "each texture has bytes of its own");
    no_error_named(host);
}
