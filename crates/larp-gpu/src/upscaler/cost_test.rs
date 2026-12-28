//! What DLSS Super Resolution costs the card, model by model, without the title: the
//! same pictures over and over, timed on the card. (Local addition.)

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::*;

const EACH: usize = 8;
/// `NVSDK_NGX_Feature_SuperSampling`.
const NGX_FEATURE_SUPER_SAMPLING: i32 = 1;

fn picture(host: &crate::host::Host, size: [u32; 2], format: DXGI_FORMAT, output: bool) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: if output { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
        ..Default::default()
    };
    let state = if output { D3D12_RESOURCE_STATE_UNORDERED_ACCESS } else { D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation.
    unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a texture");
    made.expect("a texture")
}

#[test]
#[ignore = "requires an NVIDIA card and nvngx_dlss.dll (LARP_DLSS_PATH); LARP_TEST_PRESETS, LARP_TEST_RENDER=960x544"]
fn what_each_model_costs() {
    let host = crate::host::host().expect("a D3D12 device");
    eprintln!("{}", prepare_ngx().expect("NGX"));
    let ngx = ngx().expect("NGX");
    let named = std::env::var("LARP_TEST_RENDER").unwrap_or_else(|_| "960x544".to_owned());
    let (w, h) = named.split_once('x').expect("a size");
    let render = [w.parse::<u32>().expect("a width"), h.parse::<u32>().expect("a height")];
    let output = [1920, 1080];
    let colour = picture(host, render, DXGI_FORMAT_R16G16B16A16_FLOAT, false);
    let depth = picture(host, render, DXGI_FORMAT_R32_FLOAT, false);
    let vectors = picture(host, render, DXGI_FORMAT_R16G16_FLOAT, false);
    let out = picture(host, output, DXGI_FORMAT_R16G16B16A16_FLOAT, true);
    let presets = std::env::var("LARP_TEST_PRESETS").unwrap_or_else(|_| "KJEFMLCDAB".to_owned());

    let mut queries: Option<ID3D12QueryHeap> = None;
    let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2 * EACH as u32, NodeMask: 0 };
    let mut times: Option<ID3D12Resource> = None;
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let room = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: 16 * EACH as u64,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut at = std::ptr::null_mut();
    // SAFETY: plain creation; the mapping lives as long as the buffer.
    let (allocator, list, fence) = unsafe {
        host.device.CreateQueryHeap(&desc, &mut queries).expect("a query heap");
        host.device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &room, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut times)
            .expect("a buffer");
        times.as_ref().expect("a buffer").Map(0, None, Some(&mut at)).expect("mapped");
        let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
        let list: ID3D12GraphicsCommandList =
            host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("a list");
        list.Close().expect("closed");
        let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
        (allocator, list, fence)
    };
    let (queries, times) = (queries.expect("a query heap"), times.expect("a buffer"));
    let mut sent = 0u64;
    let mut run = |record: &mut dyn FnMut(&ID3D12GraphicsCommandList)| {
        // SAFETY: the last run has finished; an open list of ours.
        unsafe {
            allocator.Reset().expect("the allocator");
            list.Reset(&allocator, None).expect("the list");
            record(&list);
            list.Close().expect("a closed list");
            sent += 1;
            assert!(matches!(host.run_own(&list, &fence, sent), crate::host::OwnRun::Submitted));
            fence.SetEventOnCompletion(sent, windows::Win32::Foundation::HANDLE::default()).expect("the list has run");
            host.device.GetDeviceRemovedReason().expect("the device is alive");
        }
    };
    // SAFETY: a plain query of a live queue.
    let frequency = host.with_queue(crate::queues::GRAPHICS, |q| unsafe { q.GetTimestampFrequency() }).expect("a frequency");

    for letter in presets.bytes() {
        let preset = u32::from(letter - b'A') + 1;
        let mut params = std::ptr::null_mut();
        // SAFETY: the core's export.
        assert!(succeeded(unsafe { (ngx.allocate)(&mut params) }));
        let map = Map { params, layout: ngx.layout };
        map.set_u32(c"CreationNodeMask", 1);
        map.set_u32(c"VisibilityNodeMask", 1);
        map.set_u32(c"Width", render[0]);
        map.set_u32(c"Height", render[1]);
        map.set_u32(c"OutWidth", output[0]);
        map.set_u32(c"OutHeight", output[1]);
        map.set_i32(c"PerfQualityValue", sr_quality(render, output));
        map.set_i32(c"DLSS.Feature.Create.Flags", 0x4b);
        map.set_i32(c"DLSS.Enable.Output.Subrects", 0);
        map.set_i32(c"FreeMemOnReleaseFeature", 1);
        for (hint, value) in sr_preset_hints(preset) {
            map.set_u32(hint, value);
        }
        let mut handle = std::ptr::null_mut();
        let mut made = 0;
        run(&mut |list| {
            // SAFETY: an open list, a map of the core's.
            made = unsafe { (ngx.create)(list.as_raw(), NGX_FEATURE_SUPER_SAMPLING, params, &mut handle) };
        });
        if !succeeded(made) || handle.is_null() {
            eprintln!("model {}: refused ({})", letter as char, result_text(made));
            continue;
        }
        let mut all = Vec::new();
        for turn in 0..60 {
            run(&mut |list| {
                map.set_resource(c"Color", colour.as_raw());
                map.set_resource(c"Output", out.as_raw());
                map.set_resource(c"Depth", depth.as_raw());
                map.set_resource(c"MotionVectors", vectors.as_raw());
                map.set_resource(c"ExposureTexture", std::ptr::null_mut());
                map.set_resource(c"DLSS.Input.Bias.Current.Color.Mask", std::ptr::null_mut());
                map.set_f32(c"Jitter.Offset.X", 0.25);
                map.set_f32(c"Jitter.Offset.Y", -0.25);
                map.set_f32(c"MV.Scale.X", 1.0);
                map.set_f32(c"MV.Scale.Y", 1.0);
                map.set_i32(c"Reset", 0);
                map.set_f32(c"Sharpness", 0.0);
                map.set_u32(c"DLSS.Render.Subrect.Dimensions.Width", render[0]);
                map.set_u32(c"DLSS.Render.Subrect.Dimensions.Height", render[1]);
                map.set_f32(c"DLSS.Pre.Exposure", 1.0);
                map.set_f32(c"DLSS.Exposure.Scale", 1.0);
                for i in 0..EACH as u32 {
                    // SAFETY: an open list, live resources in the states NGX asks for.
                    unsafe {
                        list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 2 * i);
                        let result = (ngx.evaluate)(list.as_raw(), handle, params, std::ptr::null());
                        assert!(succeeded(result), "{}", result_text(result));
                        let barrier = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
                        list.ResourceBarrier(&[barrier]);
                        list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 2 * i + 1);
                    }
                }
                // SAFETY: as above.
                unsafe { list.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2 * EACH as u32, &times, 0) };
            });
            if turn >= 20 {
                // SAFETY: the resolved ticks of a finished list.
                let ticks = unsafe { at.cast::<[u64; 2 * EACH]>().read() };
                all.extend((0..EACH).map(|i| ticks[2 * i + 1] - ticks[2 * i]));
            }
        }
        all.sort_unstable();
        let ms = |t: u64| t as f64 * 1000.0 / frequency as f64;
        eprintln!(
            "model {}: {:.3} ms on the card (median; fastest tenth {:.3}), {}x{} to {}x{}",
            letter as char,
            ms(all[all.len() / 2]),
            ms(all[all.len() / 10]),
            render[0],
            render[1],
            output[0],
            output[1]
        );
        // SAFETY: nothing of the feature's runs any more; the map is ours.
        unsafe {
            (ngx.release)(handle);
            (ngx.destroy)(params);
        }
    }
}
