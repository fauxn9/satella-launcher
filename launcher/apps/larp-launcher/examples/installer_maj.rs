//! Local tool, not of LarpMoreBetter's releases: the launcher's own setup, without its window.
//!
//! `installer_maj <install folder> <game folder> core|textures|full|check`
//!
//! `check` prepares a launch as Play does and says what it would start; it starts nothing.
use anyhow::{Context, Result, bail};
use larp_launcher::{discover, launch, native_preflight, native_setup};
use std::{path::PathBuf, sync::atomic::AtomicBool};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, source, what] = args.as_slice() else { bail!("<install folder> <game folder> core|textures|full|check") };
    let (root, source) = (PathBuf::from(root), PathBuf::from(source));
    let request = native_setup::SetupRequest::new(&root, &source);
    let cancel = AtomicBool::new(false);
    let start = std::time::Instant::now();
    let mut said = String::new();
    let mut progress = |p: native_setup::SetupProgress| {
        let line = format!("[{}/{}] {:?} {}/{} {}", p.step_index, p.step_total, p.stage, p.item_current, p.item_total, p.message);
        if line != said {
            println!("{:6.1} s {line} ({} / {} Mo)", start.elapsed().as_secs_f32(), p.bytes_done >> 20, p.bytes_total >> 20);
            said = line;
        }
    };
    let runner = native_setup::ProcessRunner;
    match what.as_str() {
        "core" => println!("{:?}", native_setup::prepare_core(&request, &runner, &cancel, &mut progress)?),
        "textures" => println!("{:?}", native_setup::bake_texture_packs(&request, &runner, &cancel, &mut progress)?),
        "full" => println!("{:?}", native_setup::run_setup(&request, &runner, &cancel, &mut progress)?),
        "check" => {
            let _ = native_preflight::NativePreflightPolicy::default();
            let ready = native_setup::check_ready(&root).context("check_ready")?;
            println!("pret : {:?} {:?}", ready.runtime_variant, ready.shaders);
            let bake = native_setup::require_texture_bake(&root, &source).context("require_texture_bake")?;
            println!("textures : {bake:?}");
            let plan = launch::preflight(&root, &discover::hardware()).context("preflight")?;
            println!("version {} exe {}", plan.release().version, plan.release().exe.display());
            for (key, value) in plan.runtime_variables() {
                println!("{key}={value}");
            }
        }
        other => bail!("{other}"),
    }
    println!("{:.1} s", start.elapsed().as_secs_f32());
    Ok(())
}
