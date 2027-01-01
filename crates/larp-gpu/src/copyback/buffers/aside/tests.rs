use super::super::{Block, Case, record};
use super::*;

#[test]
fn only_large_textures_with_full_rows_are_set_aside_each_on_a_copy_s_placement() {
    let kib = |n: u64| n << 10;
    let (places, bytes, out) = plan(
        [(kib(256), true), (kib(32), true), (kib(65) + 256, true), (kib(256), false), (kib(64), true)].into_iter(),
    );
    assert_eq!(places.as_slice(), [Some(0), None, Some(kib(256)), None, Some(kib(256) + 67_072)]);
    assert_eq!(bytes, kib(256) + 67_072 + kib(64));
    assert_eq!(out, [1, 1]);
    assert!(places.iter().flatten().all(|at| at % PLACEMENT == 0));
    let (none, bytes, out) = plan(std::iter::empty());
    assert!(none.is_empty() && bytes == 0 && out == [0, 0]);
}

#[test]
fn the_memory_set_aside_holds_the_frames_in_the_air() {
    assert_eq!(BYTES % BLOCK, 0);
    assert_eq!(BLOCK % PLACEMENT, 0);
    // The city's two sets (1 474 560 and 1 966 080 bytes), four frames each.
    let blocks: u64 = [1_474_560u64, 1_966_080].map(|n| n.div_ceil(BLOCK)).iter().sum();
    assert!(4 * blocks <= 64, "{blocks} blocks a frame");
}

#[test]
fn nothing_lands_before_its_bytes_are_down_nor_ahead_of_what_waits() {
    let line = [None, Some(3), None, None, Some(5), None];
    let at = |n, done| landable_at(n, line.iter().copied(), done);
    // Everything is down.
    assert_eq!(at(6, 5), (6, None));
    // The second set is not: what is ahead of it lands.
    assert_eq!(at(6, 4), (4, None));
    assert_eq!(at(6, 3), (4, None));
    // The first is not either.
    assert_eq!(at(6, 2), (1, None));
    // Past what the queues have run nothing is looked at.
    assert_eq!(at(4, 3), (4, None));
    assert_eq!(at(1, 0), (1, None));
    // The first thing itself waits: for that value.
    assert_eq!(landable_at(2, [Some(7), None].into_iter(), 6), (0, Some(7)));
    assert_eq!(landable_at(2, [Some(7), None].into_iter(), 7), (2, None));
    assert_eq!(landable_at(0, [Some(7)].into_iter(), 0), (0, None));
}

/// A texture of `row` bytes by `rows`, R32_FLOAT, its readback buffer, and the
/// bytes it is filled with by `list` from the upload buffer that comes back.
fn texture(
    host: &Host,
    list: &ID3D12GraphicsCommandList,
    row: u32,
    rows: u32,
    seed: u32,
) -> ((Arc<Kept>, Arc<HostTexture>), Vec<u8>, ID3D12Resource) {
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_FLOAT, DXGI_SAMPLE_DESC};
    let size = u64::from(row) * u64::from(rows);
    let bytes: Vec<u8> =
        (0..size as u32 / 4).flat_map(|i| (i.wrapping_mul(2_654_435_761) ^ seed).to_le_bytes()).collect();
    let (up, data) = host.upload_buffer(crate::hostmem::Pool::Upload, size).unwrap();
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(row / 4),
        Height: rows,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R32_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
    // SAFETY: plain creations; the upload buffer holds `size` bytes; the list
    // is open, and what it names outlives it (the caller holds all three).
    unsafe {
        host.device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made)
            .unwrap();
        let made = made.unwrap();
        host.device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut footprint), None, None, None);
        assert_eq!(footprint.Footprint.RowPitch, row);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        let dst = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&made),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let src = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&up),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
        };
        list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    pResource: std::mem::transmute_copy(&made),
                    Subresource: 0,
                    StateBefore: D3D12_RESOURCE_STATE_COPY_DEST,
                    StateAfter: D3D12_RESOURCE_STATE_COPY_SOURCE,
                }),
            },
            ..Default::default()
        }]);
        let block = Block::make(size).unwrap();
        let k = Kept {
            case: Case::WaterTarget,
            retail: None,
            buffer: block.buffer,
            data: block.data,
            size: block.size,
            rows,
            footprint,
            whole: true,
            aside: AtomicU64::new(0),
            in_air: Mutex::default(),
            ran_sent: AtomicU64::new(0),
            #[cfg(feature = "diagnostics")]
            checked: AtomicU64::new(0),
        };
        ((Arc::new(k), Arc::new(HostTexture::new_for_test(made, 0))), bytes, up)
    }
}

fn wait_for(fence: &ID3D12Fence, value: u64) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    // SAFETY: plain queries.
    while unsafe { fence.GetCompletedValue() } < value {
        assert!(std::time::Instant::now() < deadline, "the card did not get there");
        std::thread::yield_now();
    }
}

#[test]
#[ignore = "requires a D3D12 adapter with graphics and copy queues"]
fn every_byte_comes_down_to_its_own_buffer_twice_over() {
    let host = crate::host::host().unwrap();
    // SAFETY: plain creations on the host's device.
    let (queue, fence, allocator, list) = unsafe {
        let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
        let allocator: ID3D12CommandAllocator =
            host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
        let list: ID3D12GraphicsCommandList =
            host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
        (
            host.device.CreateCommandQueue::<ID3D12CommandQueue>(&desc).unwrap(),
            host.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE).unwrap(),
            allocator,
            list,
        )
    };
    let read = |k: &Kept| {
        // SAFETY: the buffer is mapped for its life, and nothing writes it now.
        unsafe { std::slice::from_raw_parts(k.data as *const u8, k.size as usize) }.to_vec()
    };
    for round in 0..2u64 {
        if round > 0 {
            // SAFETY: the card has run the round before.
            unsafe {
                allocator.Reset().unwrap();
                list.Reset(&allocator, None).unwrap();
            }
        }
        let shapes = [(1024, 256), (256, 64), (2048, 256), (512, 192), (1024, 200)];
        let (mut work, mut bytes, mut held) = (Vec::new(), Vec::new(), Vec::new());
        for (i, (row, rows)) in shapes.into_iter().enumerate() {
            let (w, b, up) = texture(host, &list, row, rows, (round as u32) << 8 | i as u32);
            work.push(w);
            bytes.push(b);
            held.push(up);
        }
        let set = make(host, &work).expect("room for the set");
        // The 16 KiB one is copied straight, the others are not.
        let aside: Vec<bool> = (0..work.len()).map(|i| set.place(i).is_some()).collect();
        assert_eq!(aside, [true, false, true, true, true]);
        assert_eq!(after(&work, Some(&set)), 0, "nothing was sent down to these buffers yet");
        record(&list, &work, &mut Vec::new(), Some(&set));
        // SAFETY: a closed list, and what it names is held until it has run.
        unsafe {
            list.Close().unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            queue.Signal(&fence, round + 1).unwrap();
        }
        let down = set.send(&fence, round + 1);
        assert!(work.iter().zip(&aside).all(|((k, _), &a)| (k.aside.load(Relaxed) == down.value) == a));
        wait_for(&beside(host).unwrap().fence, down.value);
        for ((k, _), bytes) in work.iter().zip(&bytes) {
            assert!(read(k) == *bytes, "round {round}: a texture's bytes differ");
        }
        // A copy that is down holds up neither a landing nor a straight copy.
        assert_eq!(after(&work, None), 0);
        assert_eq!(landable(1, || std::iter::once(Some(down.value))), (1, None));
        // Its blocks are free again once it is dropped, not before.
        let taken = FREE.load(Relaxed);
        assert_ne!(taken, u64::MAX);
        drop(down);
        assert_eq!(FREE.load(Relaxed), u64::MAX);
    }
}

/// The host's own way from end to end: submissions sent ahead, the thread that
/// lands them, some waited for, and the switch turned in between as
/// `BEDROCK_ALTERNE` does. Each writes its textures anew, and the card is kept
/// behind the CPU: a straight copy meets bytes still on their way down to the
/// same buffer. For a while most of the memory set aside is taken, and larger
/// sets find no room. Once a submission has landed its buffers hold its bytes
/// or a later one's, and at the end the last bytes.
#[test]
#[ignore = "requires a D3D12 adapter with graphics and copy queues, and the process to itself"]
fn what_has_landed_is_down_whichever_way_it_went() {
    use super::super::kept_mut;
    use crate::host::HostList;
    const TEXTURES: usize = 4;
    const SLOTS: usize = 6;
    const ROUNDS: u32 = 600;
    // 2 MiB each.
    const ROW: u32 = 4096;
    const ROWS: u32 = 512;
    const SIZE: u64 = ROW as u64 * ROWS as u64;
    // Over the bus twice, over two milliseconds of each submission.
    const HEAVY: u64 = 32 << 20;
    let host = crate::host::host().unwrap();
    let heavy = host.uav_buffer(crate::hostmem::Pool::ReadBack, HEAVY).unwrap();
    let heavy_down = host.read_back_buffer(crate::hostmem::Pool::ReadBack, HEAVY).unwrap();
    let land = |number: u64| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while crate::host::finished() < number {
            assert!(std::time::Instant::now() < deadline, "submission {number} did not land");
            std::thread::yield_now();
        }
    };
    let made = host.new_list().unwrap();
    let (mut work, mut ups) = (Vec::new(), Vec::new());
    for i in 0..TEXTURES {
        let ((k, copy), _, up) = texture(host, made.list(), ROW, ROWS, i as u32);
        // At rest in the copy source layout: the copies back need no barrier.
        let copy = Arc::new(HostTexture::new_for_test(copy.texture.clone(), crate::barriers::LAYOUT_COPY_SOURCE));
        kept_mut().by_resource.insert(usize::MAX - i, k.clone());
        work.push((k, copy));
        ups.push(up);
    }
    made.mark_work();
    made.close();
    land(host.fly_for_test(&[&made], true));
    let slots: Vec<Vec<(ID3D12Resource, *mut u8)>> = (0..SLOTS)
        .map(|_| (0..TEXTURES).map(|_| host.upload_buffer(crate::hostmem::Pool::Upload, SIZE).unwrap()).collect())
        .collect();
    let mut users = [0u64; SLOTS];
    let mut newest = [0u32; TEXTURES];
    let mut air: Vec<(u64, u32, usize, HostList)> = Vec::new();
    let mut seed = 0x9e37_79b9u32;
    let mut pick = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % n
    };
    // A row of texture `i` as submission `round` writes it.
    const WORDS: usize = ROW as usize / 4;
    let row = |i: usize, round: u32| [round << 8 | i as u32; WORDS];
    let holds = |i: usize, from: u32, to: u32| {
        let k: &Kept = &work[i].0;
        for r in 0..ROWS as usize {
            // SAFETY: the buffer is mapped for its life; a later submission's
            // bytes may be coming in, whole words at a time.
            let words = unsafe { (k.data as *const [u32; WORDS]).add(r).read_volatile() };
            if words == row(i, words[0] >> 8) && (from..=to).contains(&(words[0] >> 8)) {
                continue;
            }
            let wrong = words.iter().position(|v| v & 0xff != i as u32 || !(from..=to).contains(&(v >> 8)));
            assert_eq!(wrong, None, "texture {i}, row {r}: not of submissions {from} to {to}");
        }
    };
    let (mut ways, mut us) = ([0u32; 3], [0f64; 3]);
    let mut taken = None;
    for round in 1..=ROUNDS {
        match round {
            200 => {
                land(crate::host::started());
                taken = Some(take_blocks(&FREE, 40).expect("every block is free"));
            }
            400 => taken = None,
            _ => {}
        }
        let on = pick(3) != 0;
        TURNED.store(1 + u8::from(on), Relaxed);
        let slot = round as usize % SLOTS;
        land(users[slot]);
        let n = 1 + pick(TEXTURES);
        let list = host.new_list().unwrap();
        // SAFETY: an open list; both buffers outlive it.
        unsafe {
            list.list().CopyBufferRegion(&heavy_down, 0, &heavy, 0, HEAVY);
            list.list().CopyBufferRegion(&heavy_down, 0, &heavy, 0, HEAVY);
        }
        for (i, (up, data)) in slots[slot][..n].iter().enumerate() {
            let words = row(i, round);
            // SAFETY: the slot's last user has landed; the list is open, and
            // what it names lives past it.
            unsafe {
                for r in 0..ROWS as usize {
                    data.cast::<[u32; WORDS]>().add(r).copy_from_nonoverlapping(&words, 1);
                }
                let (k, copy) = &work[i];
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&copy.texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(up),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: k.footprint },
                };
                let (source, dest) = (D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
                list.list().ResourceBarrier(&[crate::host::transition(&copy.texture, source, dest)]);
                list.list().CopyTextureRegion(&to, 0, 0, 0, &from, None);
                list.list().ResourceBarrier(&[crate::host::transition(&copy.texture, dest, source)]);
            }
            newest[i] = round;
        }
        list.mark_work();
        list.close();
        kept_mut().first.extend(work[..n].iter().cloned());
        let late = pick(9) != 0;
        let sending = std::time::Instant::now();
        let number = host.fly_for_test(&[&list], late);
        let way = if !late { 2 } else { usize::from(on) };
        us[way] += sending.elapsed().as_secs_f64() * 1e6;
        ways[way] += 1;
        users[slot] = number;
        air.push((number, round, n, list));
        // The one just waited for is down already; of the others the oldest
        // where there are many, or any.
        let look = match (late, air.len()) {
            (false, all) => Some(all - 1),
            (true, all) if all > SLOTS => Some(0),
            (true, all) => (pick(4) == 0).then(|| pick(all)),
        };
        if let Some(at) = look {
            let (number, was, n, _list) = air.remove(at);
            assert!(late || crate::host::finished() >= number);
            land(number);
            for i in 0..n {
                holds(i, was, round);
            }
        }
    }
    for (number, was, n, _list) in air {
        land(number);
        for i in 0..n {
            holds(i, was, ROUNDS);
        }
    }
    for (i, &last) in newest.iter().enumerate() {
        holds(i, last, last);
    }
    drop(taken);
    TURNED.store(0, Relaxed);
    kept_mut().by_resource.clear();
    let counts = COUNTS.each_ref().map(|c| c.load(Relaxed));
    let us: [f64; 3] = std::array::from_fn(|i| us[i] / f64::from(ways[i].max(1)));
    println!(
        "switch off, on, waited for: {ways:?} submissions of {us:.1?} us on this thread, {:.1} us of them to promise a set; \
         {:.1} us to send one down on the other thread; counts {counts:?}",
        counts[PROMISE_US] as f64 / counts[SETS].max(1) as f64,
        counts[SEND_US] as f64 / counts[SETS].max(1) as f64
    );
    for way in [SETS, FULL, WAITED_FOR, LANDINGS] {
        assert!(counts[way] > 0, "way {way} was not taken: {counts:?}");
    }
    // (With the card's own validation the CPU never gets that far ahead.)
    assert!(counts[GATED] > 0 || std::env::var_os("LARP_D3D12_GBV").is_some(), "no straight copy waited: {counts:?}");
    // SAFETY: a plain query.
    unsafe { host.device.GetDeviceRemovedReason() }.unwrap();
    assert_eq!(FREE.load(Relaxed), u64::MAX, "every block came back");
}

/// How long the graphics queue is held by a frame's copies back, straight and by way of the set, as the card times it.
#[test]
#[ignore = "a measure: requires a D3D12 adapter with graphics and copy queues, and the process to itself"]
fn what_the_drawing_queue_gets_back() {
    const TIMES: u32 = 64;
    let host = crate::host::host().unwrap();
    // SAFETY: plain creations on the host's device.
    let (queue, fence, query, per_second) = unsafe {
        let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
        let queue = host.device.CreateCommandQueue::<ID3D12CommandQueue>(&desc).unwrap();
        let heap = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 };
        let mut query: Option<ID3D12QueryHeap> = None;
        host.device.CreateQueryHeap(&heap, &mut query).unwrap();
        let per_second = queue.GetTimestampFrequency().unwrap() as f64;
        (queue, host.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE).unwrap(), query.unwrap(), per_second)
    };
    let times = Block::make(16).unwrap();
    let mut value = 0;
    let mut run = |fill: &mut dyn FnMut(&ID3D12GraphicsCommandList)| {
        // SAFETY: a list of its own, closed before it runs; what it names outlives it.
        unsafe {
            let allocator: ID3D12CommandAllocator =
                host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList =
                host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
            fill(&list);
            list.Close().unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            value += 1;
            queue.Signal(&fence, value).unwrap();
            wait_for(&fence, value);
        }
        value
    };
    // What the game sends back in a frame, near the sea and in the city.
    for shapes in [
        vec![(1024, 256), (1024, 256), (1024, 256), (1024, 256), (4096, 64), (4096, 64), (2048, 256), (2048, 256), (2048, 128)],
        vec![(1024, 256), (1024, 256), (4096, 64), (2048, 128)],
        vec![(1024, 256)],
    ] {
        let (mut work, mut held) = (Vec::new(), Vec::new());
        run(&mut |list| {
            for (i, &(row, rows)) in shapes.iter().enumerate() {
                let (w, _, up) = texture(host, list, row, rows, i as u32);
                work.push(w);
                held.push(up);
            }
        });
        let bytes: u64 = work.iter().map(|(k, _)| k.size).sum();
        if make(host, &work).is_none() {
            println!("{:.2} MiB in {} copies: too little to set aside, straight as before", bytes as f64 / f64::from(1 << 20), work.len());
            continue;
        }
        let mut us = [Vec::new(), Vec::new()];
        for time in 0..2 * TIMES {
            let set = (time % 2 == 1).then(|| make(host, &work).expect("room for the set"));
            let at = run(&mut |list| {
                // SAFETY: an open list; the heap and the buffer outlive it.
                unsafe { list.EndQuery(&query, D3D12_QUERY_TYPE_TIMESTAMP, 0) };
                record(list, &work, &mut Vec::new(), set.as_deref());
                // SAFETY: as above.
                unsafe {
                    list.EndQuery(&query, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                    list.ResolveQueryData(&query, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &times.buffer, 0);
                }
            });
            // SAFETY: the card has written both.
            let [from, to] = unsafe { (times.data as *const [u64; 2]).read_volatile() };
            us[time as usize % 2].push((to - from) as f64 * 1e6 / per_second);
            if let Some(set) = set {
                let down = set.send(&fence, at);
                wait_for(&beside(host).unwrap().fence, down.value);
            }
        }
        for way in &mut us {
            way.sort_by(f64::total_cmp);
        }
        println!(
            "{:.2} MiB in {} copies: {:.1} us straight, {:.1} us by way of the set (medians of {TIMES})",
            bytes as f64 / f64::from(1 << 20), work.len(), us[0][us[0].len() / 2], us[1][us[1].len() / 2]
        );
    }
}
