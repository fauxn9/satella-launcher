//! `larp.exe prepare-shaders`: makes what the title's pipelines need before it is played, without running any of the title's code.
//!
//! The shaders are kept in two places. The layer has its own library (`precompile`), and that is enough for most of them. NVIDIA's driver does not
//! take the blobs of pipelines with mesh shaders, though: it finds those again in Windows' cache alone, which goes by the path of the program and
//! holds 1 GB for each. So there are two passes: what the layer lacks; then, from a copy of the lists alone, what only Windows keeps, into a cache
//! that is empty. Both must run as `larp.exe`, at its place: the converted title does it itself, which needs no other program put there.
//!
//! Each pass is a process of its own (`larp.exe precompile`), as this one may not hold Windows' cache open while it is cleared.
//!
//! Written for Satella on 2027-01-01. That a launcher offers it is Suspect's idea (DKSus17, 3.3); the code is not from there.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};

use crate::precompile::{PASS, PASSES};

/// What a launcher looks for in the runtime before it asks for this: an older one would take the words for the title's and start it.
#[used]
static ANSWERS: [u8; 24] = *b"larp:prepare-shaders:v1\0";

const LISTS: [&str; 2] = ["bin", "txt"];
/// So much is written at the most, with room to spare.
const ROOM: u64 = 15 << 30;
/// The copy of the lists, and behind it the process it is of.
const LISTS_OF: &str = "larp-lists-";

/// What `lmb.toml` sets for the title and its shaders go by: the variables it overrides, and whether shaders are replaced. (The rest is for a
/// title that runs: its upscaler, its frame generation.) `None` takes the variable away.
fn settings_of_shaders(
    doc: &larp_hle::settings::lmb_config::LmbDocument,
    inherited: impl Fn(&str) -> bool,
) -> Vec<(String, Option<String>)> {
    use larp_hle::settings::lmb_config::{StartupEnv, build_startup_plan};
    build_startup_plan(doc, false)
        .resolve(inherited)
        .into_iter()
        .filter_map(|change| match change {
            StartupEnv::Unset(var) => Some((var, None)),
            StartupEnv::Override(var, value) => Some((var, Some(value))),
            StartupEnv::Menu(var, value) => (var == "LARP_SHADER_REPLACE").then(|| (var.to_owned(), Some(value))),
        })
        .collect()
}

/// Has the environment say of the shaders what it says when the title is started. The file is only read.
pub(crate) fn take_settings() {
    use larp_hle::settings::lmb_config::{LmbDocument, active_path};
    let Some(doc) = active_path().and_then(|path| LmbDocument::load_file(&path).ok()) else { return };
    for (var, value) in settings_of_shaders(&doc, |var| std::env::var_os(var).is_some()) {
        // SAFETY: at the start, before any thread of ours reads the environment.
        match value {
            Some(value) => unsafe { std::env::set_var(var, value) },
            None => unsafe { std::env::remove_var(var) },
        }
    }
}

/// `larp.exe precompile …`, with what the title itself would be started with.
pub(crate) fn precompile(args: Vec<OsString>) -> Result<()> {
    #[derive(clap::Parser)]
    #[command(name = "larp precompile")]
    struct Line {
        #[command(flatten)]
        args: crate::precompile::Args,
    }
    let line = <Line as clap::Parser>::try_parse_from(std::iter::once("larp precompile".into()).chain(args))?;
    larp_gpu::progress::init_from_env();
    crate::precompile::run(&line.args)
}

/// `larp.exe prepare-shaders`.
pub(crate) fn run(exe: &Path) -> Result<()> {
    std::hint::black_box(&ANSWERS);
    larp_gpu::progress::init_from_env();
    let cache = cache_dir()?;
    let pipelines = crate::precompile::resolve_pipelines_dir(&cache, None);
    ensure!(
        pipelines.join("created-pipelines.bin").is_file(),
        "Play once first: the game itself writes the list of its shaders ({})",
        pipelines.display()
    );
    let temp = std::env::temp_dir();
    remove_old_lists(&temp, runs);
    for dir in [cache.as_path(), temp.as_path()] {
        let free = larp_hle::modules::storage::disk_free(dir);
        ensure!(free >= ROOM, "{} GB must be free on the drive of {}, {} are", ROOM >> 30, dir.display(), free >> 30);
    }
    println!("prepare: the shaders the layer keeps, in {}", pipelines.display());
    pass(exe, &cache, &pipelines, 0)?;

    // What the layer has is passed over, also where Windows lost it: the second pass starts from the lists alone.
    let lists = temp.join(format!("{LISTS_OF}{}", std::process::id()));
    let made = copy_lists(&pipelines, &lists).and_then(|()| {
        match clear_windows_cache(exe) {
            Ok(0) => {}
            Ok(n) => println!("prepare: Windows' cache of this program was cleared ({n} folder)"),
            Err(e) => println!("prepare: Windows' cache of this program stays as it is ({e:#})"),
        }
        println!("prepare: the shaders of objects, which the driver finds again in Windows' cache alone");
        pass(exe, &cache, &lists, 1)
    });
    if let Err(e) = std::fs::remove_dir_all(&lists)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        println!("prepare: {} could not be removed ({e})", lists.display());
    }
    made?;
    println!("prepare: done");
    Ok(())
}

/// A preparation that was cut short leaves its copy of the lists.
fn remove_old_lists(temp: &Path, runs: impl Fn(u32) -> bool) {
    for folder in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let name = folder.file_name();
        let Some(of) = name.to_str().and_then(|name| name.strip_prefix(LISTS_OF)?.parse::<u32>().ok()) else { continue };
        if of == std::process::id() || !runs(of) {
            let _ = std::fs::remove_dir_all(folder.path());
        }
    }
}

fn runs(process: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: a handle of ours alone, closed here.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        !handle.is_null() && CloseHandle(handle) != 0
    }
}

fn cache_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("LARP_CACHE_DIR").filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    Ok(larp_core::Config::load()?.cache_dir)
}

fn arguments(cache: &Path, pass: usize) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["precompile".into(), "--cache-dir".into(), cache.into(), "--disable-dxcache".into(), "1".into()];
    if pass == 1 {
        args.push("--without-vertex".into());
    }
    args
}

fn pass(exe: &Path, cache: &Path, pipelines: &Path, pass: usize) -> Result<()> {
    larp_gpu::progress::emit(PASSES[pass], 0, 0, "Reading the list");
    let mut command = Command::new(exe);
    command
        .args(arguments(cache, pass))
        .env("LARP_PIPELINE_CACHE_DIR", pipelines)
        .env(PASS, pass.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    use std::os::windows::process::CommandExt;
    // The PC stays usable; the workers take the class of who starts them.
    command.creation_flags(windows_sys::Win32::System::Threading::BELOW_NORMAL_PRIORITY_CLASS);
    let mut child = command.spawn().with_context(|| format!("starting {}", exe.display()))?;
    let mut out = std::io::stdout();
    for line in BufReader::new(child.stdout.take().context("no output")?).lines().map_while(Result::ok) {
        let _ = writeln!(out, "{line}");
    }
    let status = child.wait()?;
    if !status.success() {
        bail!("the shaders were not all prepared ({status})");
    }
    Ok(())
}

fn copy_lists(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir(to).with_context(|| format!("creating {}", to.display()))?;
    for entry in std::fs::read_dir(from)?.flatten() {
        let path = entry.path();
        let list = path.extension().is_some_and(|e| LISTS.iter().any(|l| e.eq_ignore_ascii_case(l)));
        if list && path.is_file() {
            std::fs::copy(&path, to.join(entry.file_name())).with_context(|| format!("copying {}", path.display()))?;
        }
    }
    Ok(())
}

/// Removes the folder Windows keeps the shaders of `exe` in, and no other: its path stands at the beginning of the files there.
fn clear_windows_cache(exe: &Path) -> Result<usize> {
    let all = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("no LOCALAPPDATA")?).join("D3DSCache");
    let mut cleared = 0;
    for folder in std::fs::read_dir(&all).with_context(|| all.display().to_string())?.flatten() {
        if folder.file_type().is_ok_and(|t| t.is_dir()) && is_cache_of(&folder.path(), exe) {
            std::fs::remove_dir_all(folder.path()).with_context(|| folder.path().display().to_string())?;
            cleared += 1;
        }
    }
    Ok(cleared)
}

fn is_cache_of(folder: &Path, exe: &Path) -> bool {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    const SHARED: u32 = 7;
    const BEGINNING: u64 = 256 << 10;
    let Some(wanted) = exe.to_str().map(str::to_ascii_lowercase).filter(|s| s.len() > 3) else { return false };
    let Ok(files) = std::fs::read_dir(folder) else { return false };
    files.flatten().any(|file| {
        let name = file.file_name().to_string_lossy().to_ascii_lowercase();
        if !(name.ends_with(".dxcache") || name.ends_with(".dxcache-wal")) {
            return false;
        }
        let Ok(open) = std::fs::OpenOptions::new().read(true).share_mode(SHARED).open(file.path()) else { return false };
        let mut head = Vec::new();
        if open.take(BEGINNING).read_to_end(&mut head).is_err() {
            return false;
        }
        head.make_ascii_lowercase();
        // (Whole: a folder of the same name with more behind it is another program's.)
        head.windows(wanted.len()).enumerate().any(|(at, here)| {
            here == wanted.as_bytes() && !head.get(at + wanted.len()).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'.')
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-prepare-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_folder_of_windows_cache_is_known_by_the_path_in_it() {
        let dir = scratch("d3ds");
        let exe = Path::new(r"C:\Games\Some Game\larp.exe");
        let write = |name: &str, file: &str, text: &[u8]| {
            let folder = dir.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(file), text).unwrap();
            folder
        };
        let ours = write("ours", "a.dxcache", b"\0\x01head\0c:\\games\\some game\\LARP.EXE\0rest");
        let wal = write("wal", "a.dxcache-wal", b"xx C:\\Games\\Some Game\\larp.exe");
        let longer = write("longer", "a.dxcache", b"C:\\Games\\Some Game\\larp.exe.old\0");
        let other = write("other", "a.dxcache", b"C:\\Games\\Other\\larp.exe\0");
        let index = write("index", "a.txt", b"C:\\Games\\Some Game\\larp.exe\0");
        assert!(is_cache_of(&ours, exe) && is_cache_of(&wal, exe));
        assert!(!is_cache_of(&longer, exe) && !is_cache_of(&other, exe) && !is_cache_of(&index, exe));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_second_pass_gets_the_lists_and_none_of_what_was_compiled() {
        let dir = scratch("lists");
        let from = dir.join("pipelines");
        std::fs::create_dir_all(from.join("gpu-1")).unwrap();
        for name in ["created-pipelines.bin", "created-shaders.bin", "drawn-pipelines.txt", "precompile.lock", "gpu-1/data.0"] {
            std::fs::write(from.join(name), name).unwrap();
        }
        let to = dir.join("lists");
        copy_lists(&from, &to).unwrap();
        let mut got: Vec<_> = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        got.sort();
        assert_eq!(got, ["created-pipelines.bin", "created-shaders.bin", "drawn-pipelines.txt"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_a_preparation_cut_short_left_goes_and_nothing_else() {
        let dir = scratch("old-lists");
        for name in ["larp-lists-7", "larp-lists-8", "larp-lists-", "larp-lists-x", "other-7"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
            std::fs::write(dir.join(name).join("created-pipelines.bin"), name).unwrap();
        }
        remove_old_lists(&dir, |process| process == 8);
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["larp-lists-", "larp-lists-8", "larp-lists-x", "other-7"]);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(runs(std::process::id()));
    }

    #[test]
    fn the_shaders_are_replaced_as_the_settings_say_for_the_title() {
        let dir = scratch("settings");
        let file = dir.join("lmb.toml");
        let told = |text: &str, inherited: &[&str]| {
            std::fs::write(&file, text).unwrap();
            let doc = larp_hle::settings::lmb_config::LmbDocument::load_file(&file).unwrap();
            settings_of_shaders(&doc, |var| inherited.contains(&var))
        };
        let auto = "[graphics]\nshader_replace = \"auto\"\nframe_generation = \"fsr\"\n[overrides]\nLARP_ONE = \"1\"\nLARP_TWO = \"\"\n";
        let replace = |value: &str| ("LARP_SHADER_REPLACE".to_owned(), Some(value.to_owned()));
        let others = [("LARP_ONE".to_owned(), Some("1".to_owned())), ("LARP_TWO".to_owned(), None)];
        let got = told(auto, &[]);
        assert!(got.contains(&replace("auto")) && others.iter().all(|o| got.contains(o)) && got.len() == 3, "{got:?}");
        assert!(!told(auto, &["LARP_SHADER_REPLACE"]).iter().any(|(var, _)| var == "LARP_SHADER_REPLACE"));
        assert_eq!(told("[graphics]\n", &[]), [replace("0")]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_passes_are_asked_for_in_words_the_tool_knows() {
        use clap::Parser;
        #[derive(Parser)]
        struct Line {
            #[command(flatten)]
            _args: crate::precompile::Args,
        }
        for pass in 0..PASSES.len() {
            let args = arguments(Path::new(r"C:\some cache"), pass);
            assert_eq!(args[0], "precompile");
            Line::try_parse_from(std::iter::once(OsString::from("larp")).chain(args.into_iter().skip(1))).unwrap();
        }
    }
}
