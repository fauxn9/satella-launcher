<p align="center"><img src="launcher/apps/larp-launcher/assets/satella.png" width="110" alt=""></p>

<h1 align="center">Satella Launcher</h1>

<p align="center"><a href="README.md">Français</a> · <b>English</b></p>

<p align="center">
  Based on <a href="https://github.com/larp-more-better/larp-more-better">LarpMoreBetter</a> 0.9.1, with more than sixty optimizations and fixes in the engine.<br>
  In five languages, already set up, and updated from the launcher.
</p>

<p align="center">
  <b><a href="https://github.com/fauxn9/satella-launcher/releases/latest">Download the latest version (Windows x64)</a></b><br>
  <a href="MODIFICATIONS.md">What changes</a> (in French) · <a href="CREDITS.md">Credits</a> · <a href="LICENSE">GPL-3.0 license</a> · <a href="https://discord.gg/2vpbcxqPAG">Discord</a>
</p>

![The launcher's home page: the Play button, the state of the PC and the quality cards, with LOW SPEC selected](docs/images/home.png)

> **No game files are provided, neither here nor in the downloads.** You need your own, legally obtained. Requests for files or links are closed without an answer.

## What's inside

LarpMoreBetter is our base. On top of it, we reworked the engine wherever it was losing time.

### Our biggest optimizations

- **Cutscenes and crowds**: the characters' faces and bodies stay in the graphics card's memory. Before, the card read all their data again from the PC's RAM on every frame. That step is now 14 to 20 times faster.
- **Long freezes**: loading wakes up as soon as the game waits for a texture. Before, everything could freeze for 0.5 to 2 seconds.
- **Sand, mud and grass**: the game reads the tracks on the ground without stopping everything else. Before, it waited on every frame until the graphics card had finished all its work.
- **Objects in the scenery**: the programs that draw them work in small groups, the way a PC graphics card does, and do only once what is the same for a whole object. The most common ones take a quarter less time, with the same picture.
- **Light, fog, clouds and sea**: twenty-six of the game's calculations rewritten by hand for a PC graphics card. The three biggest, those of the light, take 32 to 42% less time. From 1.1.0 on they are off by default: to turn them on, set "Shader replacements" to Auto on the Launch page.
- **Ray tracing**: the map of the scene is rebuilt when objects change, instead of being patched. A patched map could make the rays up to 10 times slower.
- **Textures and scenery**: they arrive alongside the drawing, and the graphics card no longer stops to wait for them.
- **FSR frame generation**: the motion search is rewritten and takes a third less time. Your car no longer smears on the road.
- **Memory**: about 160 MB given back to the graphics card, and less RAM held for nothing on 16 GB PCs.

### The picture

- **Blurry textures**: the texture pool grows as long as your PC has room, and textures get sharp again sooner.
- **Distant objects flickering on NVIDIA**: the driver can mix up the data of two objects, and we prevent it. This fix is brand new: tell us if you still see some.
- **Your car** keeps sharp textures, stickers included.
- **Light in rooms and shops**: it no longer rises and falls on its own, and no longer flickers around the shelves.
- **Trees**: the change from the 3D model to the flat picture is twice as smooth.
- **Lamps, glass and photos** (from 1.1.0 on): two lamps no longer steal each other's shadows, glass in front of water is no longer black, and the flash no longer turns phone photos white.
- **Nothing is skipped** (from 1.1.0 on): an object is no longer left out while its shader compiles, the game's calculations run to the end, and ray tracing takes in the whole scene.

### The launcher

- **Five languages** (from 1.1.0 on): English, French, Brazilian Portuguese, Arabic and Chinese. It follows Windows, and the button with the globe at the bottom of the home page changes it.
- **A new look**, with an animated background that stops when you start the game.
- **LOW SPEC selected by default**: every graphics setting is already made for a small card. The other quality cards are still there if your PC has room to spare.
- **One-click updates**: it tells you when a version comes out here.
- **Discord**: a button on the home page opens our server.

The time savings are measured outside the game, step by step, on an RTX 2060. The full list, and how to turn each change off, is in [MODIFICATIONS.md](MODIFICATIONS.md) (in French). Some of these improvements come from other free projects, adapted here: they are all in [CREDITS.md](CREDITS.md).

## Install

1. Download `SatellaLauncher-v….zip` from the [latest version](https://github.com/fauxn9/satella-launcher/releases/latest).
2. Unzip it into a new folder, on an NTFS drive. Avoid `Program Files` and synced folders (OneDrive).
3. Open `larp-launcher.exe`. Game setup opens by itself.
4. Choose the folder with your files, check the free space, then start the setup. It is done only once: expect about 70 GB, almost all of it for the textures. You can pause it.
5. When it is finished: **Play**.

### Windows shows "Windows protected your PC"

That is expected: the program is not signed (a certificate is expensive). Before you open it, you can check that your file really is the one from here. In PowerShell, next to the zip:

```powershell
Get-FileHash .\SatellaLauncher-v*.zip -Algorithm SHA256
```

The result must match the one in `SHA256SUMS.txt`, on the version's page.

## Updates

When it starts, the launcher looks for a new version **in this repository**, and nowhere else. It downloads it, checks its SHA-256, and installs it when you click "Update & Restart". Your settings, saves and textures stay in place, and you can go back to the version before.

## What you need

- Windows 10 or 11, 64-bit.
- A DirectX 12 graphics card with a recent driver.
- 16 GB of RAM recommended.

Tested in the game on a single PC: RTX 2060 6 GB, 16 GB of RAM, Windows 11, at 1080p. On another card it should work like LarpMoreBetter 0.9.1, but nobody has checked it yet.

## A problem?

Open an issue [here](https://github.com/fauxn9/satella-launcher/issues), not at LarpMoreBetter: they have nothing to do with this version. English is fine. The launcher can prepare a report (**Tools > Bug report**). Read it before you send it. For a question, come to the [Discord](https://discord.gg/2vpbcxqPAG).

## Build

You need Windows x64, the C++ tools of Visual Studio 2022, the Windows SDK 10.0.26100 and Rust (the version is in [`rust-toolchain.toml`](rust-toolchain.toml)).

```powershell
git clone --recurse-submodules https://github.com/fauxn9/satella-launcher
cd satella-launcher

# The engine
$env:RUSTFLAGS = "-C target-cpu=x86-64-v3"
cargo build --profile dist --locked --target x86_64-pc-windows-msvc -p larp
Remove-Item Env:RUSTFLAGS

# The launcher
cd launcher
cargo build --release --locked --target x86_64-pc-windows-msvc -p larp-launcher
```

The setup's tools are in [`tools`](tools/): `larp-convert`, `larp-baker`, `scarlett-gut` and `larp-hal` (this one is built with `--features full-sga157` and a plan, see [`EXTRA_DETOURS.md`](tools/larp-hal/EXTRA_DETOURS.md)). The tool that prepares the shaders is built like the engine, with `-p larp-shader-baker`.

For a complete version, [`scripts/fabriquer.ps1`](scripts/fabriquer.ps1) builds everything and puts together the folder to ship, starting from the version before, then [`scripts/publier.ps1`](scripts/publier.ps1) sends it.

The launcher's texts are in [`launcher/locales`](launcher/locales/), one file per language: one line per text, the English then the translation. Portuguese, Arabic and Chinese have not been checked yet by someone who speaks them natively: if a sentence sounds wrong, tell us.

## License and credits

All the code is under [GPL-3.0-or-later](LICENSE), like LarpMoreBetter and larp-frontier, which it comes from. Further back, the base comes from VIctory (Marvisak), XCL (ivall), and larp / CNF (roystonfernz21, larpcity/larp). The full source of each version is in this repository, at the tag of the same name. The authors are in [CREDITS.md](CREDITS.md), and the libraries shipped as they are (Microsoft, NVIDIA, AMD, Intel, SDL) in [THIRD-PARTY.txt](packaging/frontier-launcher/THIRD-PARTY.txt).

The animated picture in the background is not under this license: it belongs to its author.
