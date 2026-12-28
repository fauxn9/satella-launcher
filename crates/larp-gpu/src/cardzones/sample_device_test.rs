//! The timestamps of sampled frames (`LARP_CARD_SAMPLE`), on the card.

use super::*;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D12::{D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON, ID3D12InfoQueue};

const BYTES: u64 = 32 << 20;

fn buffer(host: &crate::host::Host) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: BYTES,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain object creation.
    unsafe {
        host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
    }
    .expect("a buffer");
    made.expect("a buffer")
}

fn free_parts() -> usize {
    FREE_PARTS.lock().unwrap().len()
}

fn stretches(name: &str) -> Option<(u64, u64)> {
    SUMS[0].lock().unwrap().as_ref().and_then(|s| s.get(name)).map(|s| (s.stretches, s.ticks))
}

/// Lists begun in a sampled frame are timed to their close, whatever comes
/// meanwhile; those under way as it began, and all outside one, are not; each
/// gives its timestamps back.
#[test]
#[ignore = "requires a GPU; run alone in its process"]
fn the_lists_of_sampled_frames_are_timed_and_no_others() {
    // SAFETY: the one test of its process, before anything reads it.
    unsafe { std::env::set_var("LARP_CARD_SAMPLE", "2") };
    let host = crate::host::host().expect("a D3D12 device");
    let layer_on = host.device.cast::<ID3D12InfoQueue>().is_ok();
    assert_eq!(layer_on, larp_core::switch::on("LARP_D3D12_DEBUG"), "the debug layer");
    assert!(sampled() && !times() && !draws_by_pipeline());
    let (from, to) = (buffer(host), buffer(host));
    let copies = |list: &HostList, name: &'static str, n: usize| {
        own(list, name);
        for _ in 0..n {
            // SAFETY: an open list and live buffers, promoted from common.
            unsafe { list.list().CopyBufferRegion(&to, 0, &from, 0, BYTES) };
            crate::barriers::flush(list);
        }
        list.mark_work();
    };
    let begun = || {
        let list = host.new_list().expect("a list");
        own(&list, START);
        list
    };
    let start = Instant::now();
    let second = |n: u64| start + Duration::from_secs(n);

    // Outside a sample: nothing.
    sample_frame(second(0));
    let outside = begun();
    copies(&outside, "outside", 1);
    outside.close();
    host.execute(&[&outside]);
    landed(0, &outside, Sending::default());
    assert_eq!(stretches("outside"), None);
    assert_eq!(FREE_PARTS.lock().unwrap().capacity(), 0, "no timestamps made before the first sample");

    // One list begun before the sample, one in it, closed behind its end.
    let before = begun();
    copies(&before, "before", 1);
    sample_frame(second(3));
    assert_eq!(state(), OPEN);
    copies(&before, "before, in the sample", 1);
    let within = begun();
    copies(&within, "one copy", 1);
    let own_list = host.new_list().expect("a list");
    layer(own_list.list(), false, "layer: a test's");
    sample_frame(second(3));
    sample_frame(second(3));
    assert_eq!(state(), SHUT, "a sample of {SAMPLE_FRAMES} frames has ended");
    copies(&within, "three copies", 3);
    copies(&own_list, "within a list of the layer's own, no mark of its", 2);
    layer_close(own_list.list());
    let after = begun();
    copies(&after, "after", 1);
    for list in [&before, &within, &own_list, &after] {
        list.close();
    }
    // (Taken for their flight before the send, as a submission's are that is
    // not waited for: one that is reads none.)
    let mut layers = layers_sent(1, 0);
    assert_eq!(layers.len(), 1);
    host.execute(&[&before, &within, &own_list, &after]);
    assert_eq!(free_parts(), PARTS as usize - 2);
    for list in [&before, &within, &after] {
        landed(0, list, Sending::default());
    }
    layers_landed(&mut layers, usize::MAX, Sending::default());
    assert_eq!(free_parts(), PARTS as usize, "every part is given back");
    for none in ["before", "before, in the sample", "after", "outside"] {
        assert_eq!(stretches(none), None, "{none}");
    }
    let hz = host.queue_clock(0).expect("the queue's clock").1 as f64;
    let ms = |name: &str| {
        let (n, ticks) = stretches(name).unwrap_or_else(|| panic!("{name} is timed"));
        assert_eq!(n, 1, "{name}");
        ticks as f64 * 1e3 / hz
    };
    let (one, three, ours) = (ms("one copy"), ms("three copies"), ms("layer: a test's"));
    println!("one copy {one:.3} ms, three copies {three:.3} ms, the layer's own two {ours:.3} ms, start {:.4} ms", ms(START));
    assert!((2.0..4.5).contains(&(three / one)), "three copies take three times one: {one} {three}");
    assert!((1.3..3.0).contains(&(ours / one)), "two copies: {one} {ours}");

    // Run again without a reset, a list is in no sum again.
    landed(0, &within, Sending::default());
    assert_eq!(stretches("one copy").map(|s| s.0), Some(1));

    // More lists than parts, and more marks than a part holds.
    sample_frame(second(6));
    assert_eq!(state(), OPEN);
    let many: Vec<HostList> = (0..PARTS as usize + 5).map(|_| begun()).collect();
    assert_eq!((free_parts(), WITHOUT_PART.load(Ordering::Relaxed)), (0, 5));
    for (i, list) in many.iter().enumerate() {
        for n in 0..if i == 7 { 300 } else { 2 } {
            copies(list, if n % 2 == 0 { "even" } else { "odd" }, usize::from(n == 0 && i == 7));
        }
        list.close();
    }
    assert_eq!(FULL.load(Ordering::Relaxed), 301 - (u64::from(PART) - 1));
    host.execute(&many.iter().collect::<Vec<_>>());
    many.iter().for_each(|list| landed(0, list, Sending::default()));
    assert_eq!(free_parts(), PARTS as usize);
    let (even, odd) = (stretches("even").expect("timed").0, stretches("odd").expect("timed").0);
    assert_eq!((even, odd), (u64::from(PARTS) - 1 + 127, u64::from(PARTS) - 1 + 127));

    // A list dropped or reset with timestamps gives them back.
    let (dropped, reset) = (begun(), begun());
    assert_eq!(free_parts(), PARTS as usize - 2);
    drop(dropped);
    reset.zones.reset();
    assert_eq!(free_parts(), PARTS as usize);
    sample_frame(second(6));
    sample_frame(second(6));

    // The line: once a minute, of the frames sampled.
    assert_eq!(sample_line(second(7)), None);
    assert_eq!(sample_line(second(66)), None, "not yet a minute");
    let line = sample_line(second(70)).expect("a line");
    println!("{line}");
    assert!(line.contains("over 4 frames in 2 samples") && line.contains("5 lists without timestamps, 46 marks not taken"));
    assert!(SUMS[0].lock().unwrap().is_none(), "taken by the line");
    assert_eq!((FRAMES.load(Ordering::Relaxed), WITHOUT_PART.load(Ordering::Relaxed)), (0, 0));
    assert_eq!(host.log_messages(), None, "the debug layer's");
}
