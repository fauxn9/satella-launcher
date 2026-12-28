//! The tables that every draw and dispatch reads, in the card's memory (`LARP_CARD_TABLES`).
use super::*;

const IN_PC: [(&str, &str); 5] = [SLOTS, NATIVE, ("LARP_PC_MATERIAL_VERIFY", "1"), ("LARP_CARD_TABLES", "0"), GPU];

/// Every record that a list writes for its dispatches is where the switch says, and is what they read.
#[test]
fn pc_native_records_are_read_from_the_cards_memory_and_from_the_pcs_with_the_switch_off() {
    let test = "draw::pc_pass::tests::native::tables::pc_native_records_are_read_from_the_cards_memory_and_from_the_pcs_with_the_switch_off";
    if relayed(test, &[&VERIFIED, &STAGED, &IN_PC]) {
        return;
    }
    let Some((mut scene, pipeline, inputs)) = compute_scene() else { return };
    let host = crate::host::host().unwrap();
    let kept = Arc::clone(scene.world.heap.host().and_then(HostHeap::identity).unwrap().records());
    let on_card = host.maps_window();
    assert_eq!(kept.has_card_pages(), on_card);
    let own = (kept.capacity_bytes() / 4) as u32;
    // (More than one page of a list holds: they turn, and every one is the card's.)
    const DISPATCHES: u32 = 600;
    let sets: Vec<_> = (0..6).map(|step| compute_entries(&scene, &inputs[step as usize % 2], step)).collect();
    let (list, mut state) = scene.list();
    let mut records = std::collections::BTreeSet::new();
    for step in 0..DISPATCHES {
        let runs = Runs { constants: (1, &PICKED), ..Runs::default() };
        scene.dispatch(&list, &mut state, pipeline, (2, &sets[step as usize % 6].0), runs);
        for gpu in state.native_places_for_test(true) {
            let dword = kept.dword_of(gpu).expect("a record of the list's");
            assert_eq!(dword >= own, on_card, "record {dword} of dispatch {step}");
            records.insert(dword);
        }
    }
    assert!(records.len() > 6, "records are written anew");
    assert_eq!((reasons(&state), counted(&state, &[Count::ComputeAdmitted, Count::LegacyPacks])), (vec![], vec![u64::from(DISPATCHES), 0]));
    assert_eq!(checks(&state), checked(u64::from(DISPATCHES)));
    assert_ne!(kept.live_dwords(), 0, "the list holds its pages");
    scene.run(list, state);
    let places: Vec<_> = sets.iter().map(|&(_, out)| (out, RESULTS)).collect();
    assert_eq!(stored(host, &places), vec![inputs[0].expected().to_vec(); 6]);
    println!("PASS SM 6.6 native records on the card: {on_card}");
}

/// A list gives back what its page has left as it closes, and another writes there before the card has run the first.
#[test]
fn pc_native_lists_give_back_what_their_page_has_left_as_they_close() {
    let test = "draw::pc_pass::tests::native::tables::pc_native_lists_give_back_what_their_page_has_left_as_they_close";
    if relayed(test, &[&VERIFIED, &STAGED, &IN_PC]) {
        return;
    }
    let Some((mut scene, pipeline, inputs)) = compute_scene() else { return };
    let host = crate::host::host().unwrap();
    let kept = Arc::clone(scene.world.heap.host().and_then(HostHeap::identity).unwrap().records());
    let on_card = kept.has_card_pages();
    let sets: Vec<_> = (0..6).map(|step| compute_entries(&scene, &inputs[step as usize % 2], step)).collect();
    let record = |scene: &mut Dispatches, list: &HostList, state: &mut State, steps: std::ops::Range<u32>| {
        let mut records = std::collections::BTreeSet::new();
        for step in steps {
            let runs = Runs { constants: (1, &PICKED), ..Runs::default() };
            scene.dispatch(list, state, pipeline, (2, &sets[step as usize % 6].0), runs);
            let places = state.native_places_for_test(true).into_iter();
            records.extend(places.map(|gpu| kept.dword_of(gpu).expect("a record of the list's")));
        }
        records
    };
    // (A long list first: its state asks for as large a page for its next.)
    let (long, mut state) = scene.list();
    record(&mut scene, &long, &mut state, 0..900);
    long.close();
    state.clear();
    state.set_heaps(&[std::ptr::from_ref::<crate::descriptor::Heap>(&scene.world.heap).cast_mut().cast()]);
    drop(long);

    let (short, fresh) = scene.list();
    drop(fresh);
    let mut first = record(&mut scene, &short, &mut state, 0..3);
    let held = kept.live_dwords();
    state.settle_before_close(&short);
    let rest = held - kept.live_dwords();
    assert_eq!((rest >= 1 << 15, rest == 0), (on_card, !on_card), "{rest} DWORDs of {held} given back");
    let (other, mut more) = scene.list();
    let second = record(&mut scene, &other, &mut more, 3..6);
    let page = *first.first().unwrap();
    assert!(!on_card || second.iter().all(|dword| (page..page + (1 << 18)).contains(dword)), "written where the page had room");
    // (Should a list go on after that, it has what it kept, then other pages.)
    first.extend(record(&mut scene, &short, &mut state, 0..300));
    assert!(first.is_disjoint(&second));
    assert_eq!((reasons(&state), reasons(&more)), (vec![], vec![]));
    scene.run(short, state);
    scene.run(other, more);
    let places: Vec<_> = sets.iter().map(|&(_, out)| (out, RESULTS)).collect();
    assert_eq!(stored(host, &places), vec![inputs[0].expected().to_vec(); 6]);
    println!("PASS SM 6.6 native lists give back the rest of their pages: {on_card}");
}

/// The card's time for lists between two timestamps each.
struct Timer {
    heap: ID3D12QueryHeap,
    back: ID3D12Resource,
    ticks: *const [u64; 2],
    ms: f64,
}

impl Timer {
    fn new(host: &crate::host::Host, lists: u32) -> Self {
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2 * lists, NodeMask: 0 };
        let (mut heap, mut data) = (None, std::ptr::null_mut());
        unsafe { host.device.CreateQueryHeap(&desc, &mut heap) }.unwrap();
        let back = host.read_back_buffer(Pool::ReadBack, u64::from(lists) * 16).unwrap();
        unsafe { back.Map(0, None, Some(&mut data)) }.unwrap();
        let hz = host.with_queue(crate::queues::GRAPHICS, |queue| unsafe { queue.GetTimestampFrequency() }).unwrap();
        Self { heap: heap.unwrap(), back, ticks: data.cast(), ms: 1000.0 / hz as f64 }
    }

    fn begin(&self, list: &HostList, at: u32) {
        unsafe { list.list().EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 2 * at) };
    }

    fn end(&self, list: &HostList, at: u32) {
        unsafe {
            list.list().EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 2 * at + 1);
            list.list().ResolveQueryData(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 2 * at, 2, &self.back, u64::from(at) * 16);
        }
    }

    fn read(&self, at: u32) -> f64 {
        let [from, to] = unsafe { self.ticks.add(at as usize).read_volatile() };
        (to - from) as f64 * self.ms
    }
}

fn median(all: &mut [f64]) -> f64 {
    all.sort_by(f64::total_cmp);
    all[all.len() / 2]
}

/// To be run alone with `LARP_CARD_TABLES` 1 and 0 in turn, and the flags of [`MEASURED`]. Lists recorded once run again
/// and again, so that the card is at its full clocks, and each dispatch has views and records of its own.
#[test]
#[ignore = "a measure, not a check"]
fn measure_small_dispatches_by_where_their_tables_are() {
    const VIEWS: u32 = 40_000;
    const SETS: u32 = 1200;
    const LISTS: u32 = 6;
    const WORK: u32 = 1800;
    let host = crate::host::host().unwrap();
    let world = TitleWorld::new(VIEWS, RING, NULL_CONSTANT);
    crate::shader_replace::open().unwrap();
    world.heap.host().and_then(HostHeap::identity).expect("an identity heap");
    let fed = title_buffer(2);
    let inputs = Inputs::at(fed, 0x11);
    inputs.write();
    feed(fed);
    material_bound(ALLOCATION);
    let pipeline: &'static HostPipeline = Box::leak(Box::new(compute_pipeline(CS)));
    BOUND.set(Some(pipeline));
    let mut scene = Dispatches { world, fed, title: Title::new() };
    certify_below_outputs(fed);
    scene.world.buffer(scene.world.handle(PICKED[0]), false, inputs.typed[1], 16, Inputs::UINT);
    scene.world.buffer(scene.world.handle(PICKED[1]), false, inputs.strided[1], 4, Inputs::STRIDED);
    scene.world.constants(scene.world.handle(VIEWS), inputs.constants, 16);
    let constants = From::Held(record_at(&scene.world, VIEWS));
    // (Views of one dispatch side by side, those of two of them far apart, as a title's.)
    let sets: Vec<(u32, [Entry; 4])> = (0..SETS)
        .map(|set| {
            let table = 64 + set * 7919 % (VIEWS / 32 - 2) * 32;
            let view = |at: u32| scene.world.handle(table + at);
            scene.world.buffer(view(0), false, inputs.typed[0], 16, Inputs::UINT);
            scene.world.buffer(view(1), false, inputs.strided[0], 4, Inputs::STRIDED);
            scene.world.buffer(view(2), true, fed + 0xC000 + 0x40 * u64::from(set % 256), RESULTS as u32, Elements::Raw);
            let index = |at: u32| From::Index(table + at);
            (table, [(SRV, 1, index(0)), (SRV, 2, index(1)), (UAV, 3, index(2)), (CBV, 0, constants)])
        })
        .collect();
    let fence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.unwrap();
    let mut sent = 0;
    for (name, chained, groups) in [
        ("1800 dispatches of one group, one behind the other", true, 1),
        ("1800 dispatches of one group at once", false, 1),
        ("1800 dispatches of 64 groups, one behind the other", true, 64),
    ] {
        let timer = Timer::new(host, LISTS);
        let mut cpu = Vec::new();
        let lists: Vec<_> = (0..LISTS)
            .map(|at| {
                let (list, mut state) = scene.list();
                timer.begin(&list, at);
                let from = std::time::Instant::now();
                for step in 0..WORK {
                    let entries = &sets[((step + at * 211) % SETS) as usize].1;
                    let runs = Runs { constants: (1, &PICKED), ..Runs::default() };
                    scene.title.flush(&scene.world, &mut state, true, [Some((2, &entries[..])), None, None, None], runs);
                    assert!(state.bind(&list, pipeline, true));
                    unsafe { list.list().Dispatch(groups, 1, 1) };
                    if chained {
                        let barrier = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
                        unsafe { list.list().ResourceBarrier(&[barrier]) };
                    }
                }
                cpu.push(from.elapsed().as_secs_f64() * 1000.0);
                timer.end(&list, at);
                assert_eq!((reasons(&state), counted(&state, &[Count::ComputeAdmitted])), (vec![], vec![u64::from(WORK)]));
                list.close();
                (list, state)
            })
            .collect();
        let raw: Vec<Option<ID3D12CommandList>> = lists.iter().map(|(list, _)| Some(list.raw_list().cast().unwrap())).collect();
        let mut times = Vec::new();
        let start = std::time::Instant::now();
        while start.elapsed().as_secs_f64() < 2.0 {
            sent += 1;
            host.with_queue(crate::queues::GRAPHICS, |queue| unsafe {
                queue.ExecuteCommandLists(&raw);
                queue.Signal(&fence, sent).unwrap();
            });
            while unsafe { fence.GetCompletedValue() } < sent {
                std::hint::spin_loop();
            }
            if start.elapsed().as_secs_f64() > 1.0 {
                times.extend((0..LISTS).map(|at| timer.read(at)));
            }
        }
        let (card, runs, cpu) = (median(&mut times), times.len(), median(&mut cpu));
        println!("tables on the card {}: {name}: card {card:.3} ms ({runs} lists), recorded in {cpu:.1} ms", u8::from(host.maps_window()));
    }
}
