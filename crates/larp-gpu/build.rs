//! Compiles D3D12 Memory Allocator and the layer's two C functions over it (`d3d12ma/`), for
//! `src/texheap.rs`, and, for `src/fgcar`, its own shaders (`mask.hlsl`, `flow.hlsl`) and AMD's frame
//! interpolation passes with our changes (`third-party/ffx-sdk-2.4.0`), and the title's programs written again by
//! hand (`src/shaders/rewritten`). Only a Windows target has D3D12.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=d3d12ma");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    car_shaders();
    rewritten_shaders();
    println!("cargo:rerun-if-env-changed=DXC");
    let fixtures: [(&str, &[&str]); 2] = [("mesh_record", &["ms", "ps"]), ("mesh_inline_cbv", &["ms", "ps", "cs"])];
    for (name, _) in fixtures {
        println!("cargo:rerun-if-changed=tests/fixtures/mesh_multidraw/{name}.hlsl");
    }
    if let Some(dxc) = std::env::var_os("DXC") {
        let dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        for (name, stage) in fixtures.iter().flat_map(|(name, stages)| stages.iter().map(move |stage| (name, stage))) {
            let status = std::process::Command::new(&dxc)
                .args(["-T", &format!("{stage}_6_6"), "-E", stage, "-Fo"])
                .arg(dir.join(format!("{name}_{stage}.dxil")))
                .arg(format!("tests/fixtures/mesh_multidraw/{name}.hlsl"))
                .status().expect("compile mesh parity fixture");
            assert!(status.success(), "mesh parity fixture failed to compile");
        }
        println!("cargo:rustc-cfg=mesh_record_fixture");
    }
    println!("cargo:rustc-check-cfg=cfg(mesh_record_fixture)");
    println!("cargo:rustc-link-arg=/EXPORT:D3D12SDKVersion,DATA");
    println!("cargo:rustc-link-arg=/EXPORT:D3D12SDKPath,DATA");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .define("_DISABLE_CONSTEXPR_MUTEX_CONSTRUCTOR", None)
        .include("d3d12ma")
        .file("d3d12ma/D3D12MemAlloc.cpp")
        .file("d3d12ma/shim.cpp")
        .warnings(false)
        .compile("larp_d3d12ma");
    cc::Build::new()
        .file("d3d12ma/seh_guard.c")
        .warnings(false)
        .compile("larp_seh_guard");
}

/// The same search as `apps/larp/build.rs`.
fn dxc() -> PathBuf {
    if let Some(named) = std::env::var_os("DXC").filter(|d| !d.is_empty()) {
        return named.into();
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    std::fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|version| version.path().join("x64").join("dxc.exe"))
        .filter(|exe| exe.is_file())
        .max()
        .unwrap_or_else(|| "dxc".into())
}

/// Output, shader (`ffx_frameinterpolation_<shader>.hlsl`), extra define.
const PASSES: [(&str, &str, Option<&str>); 4] = [
    ("disocclusion.dxil", "disocclusion_mask_pass", None),
    ("disocclusion-inverted.dxil", "disocclusion_mask_pass", Some("-DFFX_FRAMEINTERPOLATION_OPTION_INVERTED_DEPTH=1")),
    ("interpolation.dxil", "pass", None),
    ("interpolation-no-edge.dxil", "pass", Some("-DLARP_NO_EDGE_FADE=1")),
];

/// Compiles [`PASSES`], the passes of `mask.hlsl` and `flow.hlsl` into `OUT_DIR`. AMD's are compiled as
/// AMD does but for the root signature, which `src/fgcar/swap.rs` takes from AMD's.
/// (Local addition, not of LarpMoreBetter's releases; the sources are in the tree, nothing
/// is downloaded.)
fn car_shaders() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sdk = crate_dir.join("../../third-party/ffx-sdk-2.4.0/Kits/FidelityFX");
    let mask = crate_dir.join("src/fgcar/mask.hlsl");
    let flow = crate_dir.join("src/fgcar/flow.hlsl");
    for path in [&sdk, &mask, &flow] {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rerun-if-env-changed=DXC");
    let dxc = dxc();
    let fsr3 = sdk.join("framegeneration/fsr3");
    for (name, shader, define) in PASSES {
        let mut run = Command::new(&dxc);
        run.args(["-T", "cs_6_2", "-E", "CS", "-Qstrip_rootsignature", "-DFFX_GPU=1", "-DFFX_HLSL=1", "-DFFX_HALF=0"])
            .args(define)
            .arg("-I")
            .arg(fsr3.join("include/gpu"))
            .arg("-I")
            .arg(sdk.join("api/internal/gpu"));
        compile(&mut run, &fsr3.join(format!("internal/shaders/ffx_frameinterpolation_{shader}.hlsl")), name);
    }
    for pass in 0..11 {
        let mut run = Command::new(&dxc);
        compile(run.args(["-T", "cs_6_0", "-E", "main"]).arg(format!("-DPASS={pass}")), &mask, &format!("mask-{pass}.dxil"));
    }
    compile(Command::new(&dxc).args(["-T", "cs_6_0", "-E", "main"]), &flow, "flow.dxil");
}

/// The title's program (its hash), the file of `src/shaders/rewritten` that is it written again, and the define that
/// makes this one of those the file holds.
const REWRITTEN: [(&str, &str, Option<&str>); 26] = [
    ("940c2635dc1312f4", "diffuse_gather.hlsl", Some("-DTHIN_LIGHT=1")),
    ("2dc364df5d3278b8", "diffuse_gather.hlsl", Some("-DTHIN_LIGHT=0")),
    ("34fb51b8a0312e82", "light_resolve.hlsl", None),
    ("3b471c122be79b3e", "meshlet_sort.hlsl", Some("-DWALLS=0")),
    ("764ca63daec9c616", "meshlet_sort.hlsl", Some("-DWALLS=1")),
    ("8bbcbda6008eaa37", "air_gather.hlsl", Some("-DGATHER_CLASS=2")),
    ("df3aef23e6df0b24", "air_gather.hlsl", Some("-DGATHER_CLASS=6")),
    ("b3077d23eaff71b8", "air_gather.hlsl", Some("-DGATHER_CLASS=14")),
    ("776d835da5ffa646", "air_gather.hlsl", Some("-DGATHER_CLASS=18")),
    ("ede59e0c382bd4d9", "air_gather.hlsl", Some("-DGATHER_CLASS=30")),
    ("fd46520032208bed", "luminance_grid.hlsl", None),
    ("488b12f581b37bfc", "uncovered_pixels.hlsl", None),
    ("2809db6c31de483d", "ray_bins.hlsl", Some("-DLEFT_OVER=0")),
    ("9d1d228b02e56a96", "ray_bins.hlsl", Some("-DLEFT_OVER=1")),
    ("bad01f53f53248e5", "lighting_tiles.hlsl", None),
    ("f1eff11f31566a6e", "merge_sort.hlsl", None),
    ("9f017d9011377efa", "piece_culling.hlsl", None),
    ("87bf9e3f2bf2f052", "piece_culling.hlsl", Some("-DWALLS=1")),
    ("0452fc2d2e2fc4c3", "piece_culling.hlsl", Some("-DLAST_FRAME=1")),
    ("ddff4833d895caf0", "sea_waves.hlsl", None),
    ("811d22a5c9d794db", "sea_waves.hlsl", Some("-DCOLUMNS=1")),
    ("7ddd1b511732d145", "fog_cells.hlsl", None),
    ("d3e5b737ea7cc150", "light_cells.hlsl", None),
    ("3811b0734e389cd6", "near_blur.hlsl", None),
    ("11eeb27c2d15980d", "tile_lights.hlsl", None),
    ("5c6224a6bc3a4066", "block_maximum.hlsl", None),
];

/// Compiles [`REWRITTEN`] into `OUT_DIR` as `<hash>.pc.dxil`, for `src/shader_replace/native.rs`.
/// (Local addition, not of LarpMoreBetter's releases.)
fn rewritten_shaders() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shaders/rewritten");
    println!("cargo:rerun-if-changed={}", dir.display());
    let dxc = dxc();
    for (hash, source, define) in REWRITTEN {
        let mut run = Command::new(&dxc);
        run.args(["-T", "cs_6_6", "-E", "main", "-Qstrip_reflect", "-Qstrip_debug", "-WX"]).args(define);
        compile_as("2021", &mut run, &dir.join(source), &format!("{hash}.pc.dxil"));
    }
}

fn compile(dxc: &mut Command, source: &Path, name: &str) {
    compile_as("2018", dxc, source, name);
}

/// Compiles `source` as HLSL of the year `language` to `name` in `OUT_DIR`.
fn compile_as(language: &str, dxc: &mut Command, source: &Path, name: &str) {
    let to = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join(name);
    let run = dxc
        .args(["-nologo", "-O3", "-HV", language, "-Fo"])
        .arg(&to)
        .arg(source)
        .output()
        .unwrap_or_else(|e| panic!("{dxc:?} did not start: {e}; name the compiler in DXC"));
    assert!(run.status.success(), "{name}:\n{}", String::from_utf8_lossy(&run.stderr));
    let made = std::fs::read(&to).unwrap_or_else(|e| panic!("{}: {e}", to.display()));
    // The container's checksum: native D3D12 refuses one of zeroes.
    assert!(
        made.starts_with(b"DXBC") && made[4..20].iter().any(|&b| b != 0),
        "{name} is not signed: no dxil.dll beside dxc.exe"
    );
}
