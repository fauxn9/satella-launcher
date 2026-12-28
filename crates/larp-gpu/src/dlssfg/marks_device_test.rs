//! The car's marks ([`crate::fgcar::mask`]) on the real card without the title: made-up
//! screens of vehicles, people, depth jumps and motion, a print of the field each frame
//! gives, and the card's time. Two versions of the passes that print the same made the
//! same fields, bit for bit. (Local addition.)

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::fsr_device_test::{Through, buffer, half};
use super::*;

/// A small generator of numbers, the same in every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.roll() % n.max(1)
    }
    fn between(&mut self, least: f32, most: f32) -> f32 {
        least + (most - least) * (self.roll() & 0xffff) as f32 / 65535.0
    }
}

/// What stands on the road: a box or an oval of one stencil, its distance, how that
/// leans, and its motion in pixels.
#[derive(Clone, Copy)]
struct Thing {
    at: [f32; 4],
    oval: bool,
    stencil: u8,
    distance: f32,
    lean: f32,
    motion: [f32; 2],
}

struct Screen {
    things: Vec<Thing>,
    road: f32,
    rough: f32,
    fov: f32,
    reset: bool,
    shadow: bool,
}

/// Frame `n` of a drive: the player's car about where the chase camera holds it, others
/// around and over it, with the odd frame of anything at all.
fn screen(n: u32, dice: &mut Dice) -> Screen {
    let mut things = Vec::new();
    let odd = n % 7 == 6;
    // Others first: the player's car stands before them.
    for _ in 0..dice.below(6) {
        let (x, y) = (dice.between(0.0, 1.0), dice.between(0.35, 1.0));
        let (w, h) = (dice.between(0.02, 0.35), dice.between(0.02, 0.3));
        things.push(Thing {
            at: [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0],
            oval: dice.below(2) == 0,
            stencil: [0x42, 0x40, 0x41, 0x43, 0x02, 0xc2][dice.below(6) as usize],
            distance: dice.between(2.0, 9.0),
            lean: dice.between(-1.0, 1.0),
            motion: [dice.between(-20.0, 20.0), dice.between(-8.0, 8.0)],
        });
    }
    if !(odd && dice.below(2) == 0) {
        let slip = dice.between(0.0, if odd { 30.0 } else { 3.0 });
        let (x, y) = (dice.between(0.46, 0.54), dice.between(0.70, 0.80));
        let (w, h) = (dice.between(0.08, 0.24), dice.between(0.12, 0.30));
        let distance = dice.between(2.2, 4.0);
        let body = |at: [f32; 4], oval, stencil, distance, lean| Thing { at, oval, stencil, distance, lean, motion: [slip, 0.3 * slip] };
        things.push(body([x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0], false, 0x42, distance, 0.4));
        things.push(body([x - w / 3.0, y - h / 2.2, x + w / 3.0, y - h / 5.0], false, 0x40, distance * 1.01, 0.4));
        things.push(body([x - w / 6.0, y - h / 2.6, x, y - h / 6.0], true, 0x41, distance * 1.02, 0.1));
        things.push(body([x - w / 2.0, y + h / 2.4, x - w / 3.5, y + h / 1.8], true, 0x40, distance * 0.98, 0.0));
        things.push(body([x + w / 3.5, y + h / 2.4, x + w / 2.0, y + h / 1.8], true, 0x40, distance * 0.98, 0.0));
        things.push(body([x + w / 2.0, y - h / 4.0, x + w / 1.8, y - h / 6.0], false, 0x40, distance * dice.between(0.9, 1.0), 0.0));
    }
    Screen {
        things,
        road: [0.0, 4.0, 14.0, 60.0][dice.below(4) as usize],
        rough: [0.0, 0.0, 0.03, 0.08][dice.below(4) as usize],
        fov: dice.between(0.85, 0.95),
        reset: n == 0 || n % 23 == 22,
        shadow: n % 5 != 4,
    }
}

/// The screen's depth (near is 1), stencil and motion, texel by texel.
fn drawn(s: &Screen, size: [u32; 2], dice: &mut Dice) -> (Vec<[u8; 4]>, Vec<[u8; 1]>, Vec<[u8; 4]>) {
    let count = (size[0] * size[1]) as usize;
    let (mut depth, mut stencil, mut motion) = (Vec::with_capacity(count), Vec::with_capacity(count), Vec::with_capacity(count));
    let grain: Vec<f32> = (0..4096).map(|_| dice.between(-1.0, 1.0)).collect();
    for y in 0..size[1] {
        let v = (y as f32 + 0.5) / size[1] as f32;
        for x in 0..size[0] {
            let u = (x as f32 + 0.5) / size[0] as f32;
            let mut distance = if v > 0.4 { 1.2 / (v - 0.4 + 0.004) } else { 4000.0 };
            let mut mark = 0u8;
            let mut moved = [(u - 0.5) * s.road * 0.4, s.road * (v - 0.4).max(0.0) * 1.6];
            for t in &s.things {
                let (a, b) = ((u - t.at[0]) / (t.at[2] - t.at[0]), (v - t.at[1]) / (t.at[3] - t.at[1]));
                let inside = (0.0..1.0).contains(&a) && (0.0..1.0).contains(&b) && (!t.oval || (a - 0.5).hypot(b - 0.5) < 0.5);
                if inside {
                    (distance, mark, moved) = (t.distance + t.lean * (1.0 - b), t.stencil, t.motion);
                }
            }
            let g = grain[((x.wrapping_mul(2654435761) ^ y.wrapping_mul(40503)) >> 7) as usize & 4095];
            distance *= 1.0 + s.rough * g;
            depth.push((0.1 / distance.max(0.1)).to_le_bytes());
            stencil.push([mark]);
            let [mx, my] = moved.map(|m| half(m).to_le_bytes());
            motion.push([mx[0], mx[1], my[0], my[1]]);
        }
    }
    (depth, stencil, motion)
}

fn print(texels: &[[u8; 4]]) -> u64 {
    texels.iter().fold(0xcbf2_9ce4_8422_2325, |h, t| (h ^ u64::from(u32::from_le_bytes(*t))).wrapping_mul(0x100_0000_01b3))
}

#[test]
#[ignore = "requires a GPU; LARP_TEST_FRAMES, LARP_TEST_RENDER=960x544, LARP_TEST_TIMES"]
fn the_cars_marks_print_the_same() {
    let asked = |name: &str, or: u32| std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(or);
    let (frames, again) = (asked("LARP_TEST_FRAMES", 46), asked("LARP_TEST_TIMES", 200));
    let named = std::env::var("LARP_TEST_RENDER").unwrap_or_else(|_| "960x544".to_owned());
    let (w, h) = named.split_once('x').expect("a size");
    let render = [w.parse::<u32>().expect("a width"), h.parse::<u32>().expect("a height")];
    let host = crate::host::host().expect("a D3D12 device");
    let layer = host.device.cast::<ID3D12InfoQueue>().is_ok();
    assert_eq!(layer, larp_core::switch::on("LARP_D3D12_DEBUG"), "the debug layer");
    let depth = Through::input(host, render, DXGI_FORMAT_R32G8X24_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, 2);
    let vectors = Through::input(host, render, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE, 1);
    // The start, the end, and behind each pass.
    const STOPS: usize = 32;
    let (times, times_at) = buffer(host, D3D12_HEAP_TYPE_READBACK, 8 * STOPS as u64);
    let mut queries: Option<ID3D12QueryHeap> = None;
    let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: STOPS as u32, NodeMask: 0 };
    // SAFETY: plain creation.
    let fence: ID3D12Fence = unsafe {
        host.device.CreateQueryHeap(&desc, &mut queries).expect("a query heap");
        host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence")
    };
    let queries = queries.expect("a query heap");
    let mut own = own_list(host).expect("a list");
    let mut car: Option<crate::fgcar::mask::Mask> = None;
    let mut out: Option<Through> = None;
    let mut dice = Dice(0x5EED_CA25);
    let mut all = 0u64;
    let mut ticks: Vec<u64> = Vec::new();
    // By pass, once the whole is timed: (its number, what each run of it took).
    let mut passes: Vec<(usize, Vec<u64>)> = Vec::new();
    let mut last = screen(1, &mut dice);
    for frame in 0..frames + 2 * again {
        let first = frame < frames;
        let by_pass = frame >= frames + again;
        let mut ran: Vec<usize> = Vec::new();
        if first {
            last = screen(frame, &mut dice);
            let (d, s, m) = drawn(&last, render, &mut dice);
            depth.write(0, &d);
            depth.write(1, &s);
            vectors.write(0, &m);
        }
        let inputs = Inputs {
            copies: Arc::new(InputCopies { depth: depth.texture.clone(), vectors: vectors.texture.clone(), made_for: [(0, 0, 0); 2] }),
            render,
            vectors_size: render,
            vectors_scale: [1.0, 1.0],
            jitter: [0.0; 2],
            reset: false,
            planes: [0.1, 5000.0],
            fov: last.fov,
            depth_inverted: true,
            vectors_jittered: false,
            vectors_at_output: false,
            camera: None,
            synced_view: None,
            late_input: None,
        };
        let (mut old, mut table) = (None, None);
        // SAFETY: the list's last run has finished (waited for below); every texture is in
        // its state of rest and left there.
        unsafe {
            own.allocator.Reset().expect("the allocator");
            own.list.Reset(&own.allocator, None).expect("the list");
            let list = &own.list;
            if first {
                depth.copy(list, false);
                vectors.copy(list, false);
            }
            list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            let field = if by_pass {
                let from = crate::fgcar::mask::Inputs {
                    depth: &depth.texture,
                    vectors: &vectors.texture,
                    render,
                    vectors_size: render,
                    vectors_scale: [1.0, 1.0],
                    depth_inverted: true,
                    reset: false,
                    shadow: last.shadow,
                    fov: last.fov,
                };
                let after = |pass| {
                    ran.push(pass);
                    list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 1 + ran.len() as u32);
                };
                let (field, held) = car.as_mut().expect("the marks").record_with(list, &from, after).expect("a field");
                table = Some(held);
                field.clone()
            } else {
                car_field(&mut car, &mut old, &mut table, list, &inputs, first && last.reset, last.shadow).expect("a field").clone()
            };
            list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            list.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2 + ran.len() as u32, &times, 0);
            if first {
                out.get_or_insert_with(|| Through::new(host, D3D12_HEAP_TYPE_READBACK, field, INPUT_REST, 1)).copy(list, true);
            }
            own.list.Close().expect("a closed list");
            own.sent += 1;
            assert!(matches!(host.run_own(&own.list, &fence, own.sent), crate::host::OwnRun::Submitted));
            fence.SetEventOnCompletion(own.sent, windows::Win32::Foundation::HANDLE::default()).expect("the list has run");
            host.device.GetDeviceRemovedReason().expect("the device is alive");
        }
        assert_eq!(host.log_messages(), None, "the debug layer's (frame {frame})");
        drop(table);
        if first {
            let field = out.as_ref().expect("a field").read::<4>();
            let (one, set) = (print(&field), field.iter().filter(|t| **t != [0; 4]).count());
            all = all.rotate_left(7) ^ one;
            println!("frame {frame:3} things {:2} road {:4.1} reset {} shadow {}: {one:016x}, {set} texels set", last.things.len(), last.road, u8::from(last.reset), u8::from(last.shadow));
        } else {
            // SAFETY: as many resolved ticks as were asked for, and room for the rest.
            let t = unsafe { times_at.cast::<[u64; STOPS]>().read() };
            if by_pass {
                passes.resize_with(ran.len(), Default::default);
                let mut before = t[0];
                for (i, &pass) in ran.iter().enumerate() {
                    passes[i].0 = pass;
                    passes[i].1.push(t[2 + i].saturating_sub(before));
                    before = t[2 + i];
                }
            } else if frame >= frames + again / 2 {
                ticks.push(t[1] - t[0]);
            }
        }
    }
    println!("all {render:?}: {all:016x}");
    // SAFETY: a plain query of a live queue.
    let hz = host.with_queue(crate::queues::GRAPHICS, |q| unsafe { q.GetTimestampFrequency() }).expect("a frequency");
    let median = |ticks: &mut Vec<u64>| {
        ticks.sort_unstable();
        ticks.get(ticks.len() / 2).map_or(0.0, |&t| t as f64 * 1e6 / hz as f64)
    };
    let each: Vec<String> = passes.iter_mut().map(|(pass, ticks)| format!("{pass}: {:.1}", median(ticks))).collect();
    eprintln!("card time, median: marks {:.3} ms; by pass, us: {}", median(&mut ticks) / 1e3, each.join(", "));
}
