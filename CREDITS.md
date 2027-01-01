# Crédits

Satella Launcher est une version modifiée de [LarpMoreBetter](https://github.com/larp-more-better/larp-more-better) 0.9.1. Presque tout le travail est le leur, et celui de [larp-frontier](https://git.gtahub.st/cuddlyblanket/larp-frontier) (CuddlyBlanket), dont LarpMoreBetter part. Leur page de crédits est gardée telle quelle plus bas, avec nos ajouts signalés.

Encore avant larp-frontier, la base vient de VIctory (Marvisak), de XCL (ivall), et de larp / CNF (roystonfernz21, larpcity/larp). Merci à eux aussi.

Ce que cette version doit à d'autres projets, tous sous `GPL-3.0-or-later` sauf mention contraire :

| Quoi | D'où |
|---|---|
| Densité de la foule et du trafic, fenêtres lointaines la nuit, ordre de lecture des textures | skuza-oss/vodka |
| Un seul arrêt de la carte pour toutes les fenêtres | recompdev/tequila |
| Cinq calculs réécrits | InternalEXE/coroq 1.5.1, adaptés |
| Dix autres calculs réécrits (nuages, rayons, luminance, pixels découverts, lumières par tuiles) | recompdev/tequila et [sanzaru-js/Bedrock](https://github.com/sanzaru-js/Bedrock), en partie par [2archiver/Shiraz](https://github.com/2archiver/Shiraz) 4.1 : le détail est plus bas |
| Arbres lointains qui clignotent | manupa14, par [DKSus17/Suspect](https://github.com/DKSus17/Suspect) 3.3.0 |
| Objets dessinés par groupes de 32 (`emit/bitcode/mesh_fold.rs`, `opt/mesh_fold_v2.rs`) | la méthode est de LarpMoreBetter ; l'idée de l'étendre vient de recompdev/tequila 1.1.0, le code est écrit ici |
| Cinq calculs réécrits de plus (cases de brouillard et de lumières, lumières d'un carreau, flou proche, maximum d'un bloc) | recompdev/tequila 1.1.0, adaptés : le détail est plus bas |
| Lumière autour des étagères (`larp-guards/src/own_place.rs`) | r3d, par recompdev/tequila 1.1.0 |
| Rayons de la lumière qui rebondit (`larp-guards/src/long_rays.rs`) | le constat est dans les notes de cnf (roystonfernz21), le code est écrit ici |
| Motif de points sur 64 images (`apps/larp/src/long_noise.rs`), vagues à la vraie vitesse (`larp-guards/src/water_step.rs`) | freshdyn0 (LarpSandwich), par recompdev/tequila 1.1.0 |
| Passage plus doux des arbres (`larp-guards/src/tree_fade.rs`) | Marc Mas et recompdev/tequila 1.1.0, après brunofgmag (larp-more-better, proposition 1128) et 0xcreate0 (VODKA) |
| Pluie qui monte et baisse en douceur (`apps/larp/src/rain.rs`) | Marc Mas, par recompdev/tequila 1.1.0 |
| Largeur des câbles électriques | PengVIn, par recompdev/tequila 1.1.0 |
| Calcul qui tourne sans fin | trustno1-coder (Darner), par recompdev/tequila 1.1.0 |
| Ombres des lampes, ombres des objets qui viennent d'apparaître, luminosité, photos du téléphone, vitres et eau, comptes à rebours, grille de lumière (`larp-guards/src/` : `lamp_maps.rs`, `first_move.rs`, `exposure.rs`, `photo_flash.rs`, `few_bytes.rs`) | [SavageCore/EngineHook](https://git.gtahub.st/SavageCore/EngineHook), qui en tient une partie de Shiraz, Mandy, Darner, et de Coroq et Victory Fidelity par Visix |
| Coins lointains de la zone détaillée (`larp-guards/src/far_corners.rs`) | trouvé par PengVIn, repris par 808squigg (Fidelity), puis par DKSus17/Suspect 3.3.0 |
| Petits carrés sous les impacts et le feu | Yotikz, par sanzaru-js/Bedrock et 2archiver/Shiraz |
| Carrés sombres dans les ombres du soleil | frizzynero et clemthohere, par DKSus17/Suspect |
| Grain des reflets | Bionov, par DKSus17/Suspect |
| Liste des effets | DKSus17/Suspect |
| Carte figée par les particules (constantes des lots de calcul, comptes bornés) | DKSus17/Suspect |
| Relectures par la file de copie (`copyback/buffers/aside.rs`) | sanzaru-js/Bedrock, adapté |
| Protections contre les plantages (`crates/larp-guards`) | 2archiver/Shiraz 4.1, qui en tient la plupart de Mandy classic ; d'autres de Bedrock, Coroq 1.6.0, Darner, Suspect, Polka et qfv ; quatorze de recompdev/tequila 1.1.0, qui en tient une partie de Darner (trustno1-coder), Rum et Coroq, LarpSandwich (MochaMishu), VK (grosterr), sanleesam, Elinchi, PengVIn et VODKA (skuza) ; deux de SavageCore/EngineHook. Chaque fichier nomme sa source |
| Noms enlevés des journaux (`larp-core/src/private.rs`) | 2archiver/Shiraz 4.1 |
| Préparer les shaders depuis le launcher | l'idée est de DKSus17/Suspect 3.3, le code est écrit ici |
| Boucles des shaders sans limite de tours (`structure/stragglers.rs`, `ir/idle_loops.rs`) | [lewisdoesstuff/qfv](https://github.com/lewisdoesstuff/qfv), adapté |
| Un cadrage par fil d'éclairage | bugs trouvés par skuza-oss/vodka (3051 et 5123), corrigés aussi par recompdev/tequila et DKSus17/Suspect 2.3.0 |
| Génération d'images FSR | sazory28/vodka-nomesh-lowspec et cgz12345/vodka-legacy, sur les sources d'AMD FidelityFX SDK 2.4.0 (licence MIT, en tête de chaque fichier) |
| Garde des constantes sur NVIDIA | LarpMoreBetter 0.8.0 : PoPoGH (constat) et alfredhermesthethird |

L'image animée du fond appartient à son auteur (signature « SENJOUGAHARA » dans l'image). Elle n'est pas sous GPL.

---

# Credits and Build Lineage

## Upstream foundation

This project is a branch from [larp-frontier](https://git.gtahub.st/cuddlyblanket/larp-frontier) from CuddlyBlanket on Forgejo (not on github, but it is GPL-3.0-or-later). It is specifically on the 0.6 branch and is trying to be compatible with the 0.6 launcher specifically from larp-frontier (`3355eda`). It includes the Xbox Series GDK loader, some host modules, a d3d12 translation layer and a shader compiler.

Earlier base lineage, inherited underneath larp-frontier: VIctory (Marvisak), XCL (ivall), and larp / CNF (roystonfernz21, larpcity/larp). (Added by Satella Launcher, not in LarpMoreBetter's releases.)

## Release chain from `larp-frontier` (`3355eda`) to `v0.6.3`

The larp-more-better repository is a set of larp-frontier changes recorded in a series of commits from the base 3355eda commit.

Every tagged release, the full engine source is committed at the root of the repository and the launcher source is at launcher/

The BUILD.txt file is a text file that is included in Windows archived files that details the engine commit and SHA256SUMS.txt is another text file that has checksums of binaries.

| Release | Engine / tag commit | Crates and paths | Recorded changes on top of `larp-frontier` (`3355eda`) |
|---|---|---|---|
| `v0.6.0` | `fe98c7b` | `crates/larp-gpu/`, `crates/larp-shader/`, `crates/larp-hle/`, `launcher/` | Parallel four-packfile `cache-v06` precompilation, 8 to 10 GB VRAM streaming cap with WDDM spill guard, planar and interior mirror constant-binding recovery (`#22`), free core placement on Intel hybrid CPUs (`f10205c`), DLAA mip-bias cap (`#46`, `ea948d4`), submerged-volume column-partition fix (`#90`, `moistman7`), native `5120x2160` ultrawide (`#124`, `33b5dfc`), and standalone Rust Desktop Launcher (`launcher/`) |
| `v0.6.1` | `5d9aea1` | `crates/larp-gpu/`, `crates/larp-ingame-ui/`, `packaging/frontier-launcher/` | Dedicated present-queue and 10-bit HDR10 Quick Side Panel and HUD rendering, wrapping menu navigation, `tree_tessellation_enabled` defaulting to `off` (`030a9dd`), and live presented FPS with active frame generator in the compact HUD (`04952d1`) |
| `v0.6.2` | `47542cc` (`a712fff`) | `crates/larp-shader/`, `crates/larp-ingame-ui/`, `packaging/frontier-launcher/` | Opt-in controller `Start+Select` chord (`a88b126`), live-lane gating and 32-bit tile-flag reads in the four tiled shadow classifiers (`490c1c5`), single-wave shared-memory merge barriers (`4d2ba45`), `LARP_TILED_SHADOWS=stripped` dispatch order (`cfdb762`), and `shader_replace = auto` (`406c3b8`) |
| `v0.6.3` | `5c6340c` (`e605cbd`) | `crates/larp-shader/src/emit/`, `crates/larp-gpu/src/perf_flags.rs`, `launcher/compat/v0.6/` | Zero bundled replacement shaders (`bin\shader-replace\` removed), native `CS_SortRayTiles` (`a1bf269d5b19f025`) and `b1317a69b11072be` radix-sort translation (`c4b86a9`, `64b80db`, verified with `zecadinha` and `skodar`), and conservative default-off `LARP_HEAP_PASS_CLAIM`, `LARP_DEEP_BARRIERS` and `LARP_COPY_BATCH_BARRIERS` across engine and launchers (`e605cbd`) |
| `v0.8.0` | `4f79012` / launcher `f2d40e6` | `crates/`, `apps/`, `launcher/` | Fat-LTO + PGO portable `x86-64-v3` and Zen 5 builds, 2 MB Large Pages (`MIMALLOC_ALLOW_LARGE_OS_PAGES=1` + Win32 LSA helper + UAC split-token detection), VBS/HVCI & Power Saver preflight warnings, NVIDIA Streamline FG (`skodar`), Beer RR raw reflections & varied weather (`Beer`), Vodka shader optimizations & `#4044`/`#4224`/`#4312` fixes (`Vodka`), DualSense USB/Bluetooth PS5 haptics (`dualsense-ps5-compatibility`, `DualSense PS5 Parity`, `SAxense`), NVIDIA foliage flicker (`alfredhermesthethird`), far-lamp `TextureCubeArray` (`#248`/`#129`), Vignette-OFF bilateral-grid fix, DLSS SR idle-release hitch fix, live DLSS mode switch (`#305`, `EmanuelErnesto`), 5K/ultrawide lighting tiles (`#284`, `plt-ops`), PS5 Pro preset (`Feroz`), water disturber order (`#217`, `@Phantom`), Intel XeSS 3.0.2 bundling, and unified `lmb.toml` settings/presets |
| `v0.8.1` | `ec5b73a` / launcher `dae869d` | `crates/`, `apps/`, `launcher/` | Beer RR ray capture after culling and restored water/glass guide layers (`Beer`), Beer RR on in the PS5 Pro and High End PC presets, `D16_S8` depth-bias scaling for headlight shadow ripples (`Beer`), `#4020` mip-streaming repair and complete-texture guard (`Vodka`), 12 GiB+ mip-pressure recovery, MVFG backend, RTX 40-series `3x`-`6x` MFG and RTX 20/30-series external MFG proxy rule, FG Camera Mode with non-16:9 Synced (GPU) fix, `Streamline (Skodar)` label (`skodar`), Sony-only DualSense haptics with Xbox rumble restored, personal `card_budget`, v0.6.3 frosted-glass HUD and 27 advanced F10 rows (RenoDX HDR sliders), and launcher self-contained Large Pages setup, bounded cache carry, DLC reconciliation, strict NVIDIA profile probe, one-click pagefile fix and PS5 Pro preset parity |

## Reproducing a release from source

Building from source is possible but it does require some specific things:
windows 10 or 11 64 bit
Visual studio 2022 build tools with c++ support
The windows sdk
rust 1.98.1. You can pin this version in rust-toolchain.toml file.

It seems that the bin/larp.exe binary is built for x86-64-v3 with the dist Cargo profile and the bin/larp-znver5.exe is built with znver5 and the release-znver5 profile.

This file is used to ensure parity between launcher/compat/v0.6/ and Desktop Launcher settings as well as pinning engine shas.

```powershell
# 1. Verify workspace tests
cargo test --workspace --locked

# 2. Build bin\larp.exe (x86-64-v3 Fat-LTO profile)
$env:RUSTFLAGS = "-C target-cpu=x86-64-v3"
cargo build --profile dist --locked --target x86_64-pc-windows-msvc -p larp

# 3. Build bin\larp-znver5.exe (AMD Zen 5 Fat-LTO profile)
$env:RUSTFLAGS = "-C target-cpu=znver5"
cargo build --profile release-znver5 --locked --target x86_64-pc-windows-msvc -p larp

# 4. Test and build larp-launcher.exe
Set-Location launcher
Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
cargo test --locked --release
cargo build --locked --release --target x86_64-pc-windows-msvc -p larp-launcher
```

## Programs of other projects

The programs of `crates/larp-gpu/src/shaders/rewritten/` (two gathers of diffuse light, its resolve over time, two sorts of the pieces of objects) are by the Coroq contributors, Copyright (C) 2026, `GPL-3.0-or-later` (Coroq 1.5.1). They are changed here: the registers are those of our native root signature, and what they compute was brought to what our translations of the title's programs compute. (Added by Satella Launcher, not in LarpMoreBetter's releases.)

`air_gather.hlsl` in the same folder (the march through the air of the screen tiles with clouds) is by recompdev, from Tequila (`337da2c`, `GPL-3.0-or-later`), taken from Shiraz 4.1 (2archiver, `GPL-3.0-or-later`). Changed on 2027-01-01: the views, constants and samplers are those of our translations, and the forms for tiles with local lights are left out.

Four more in the same folder, added on 2027-01-01 with the views, constants and samplers of our translations:

- `luminance_grid.hlsl`, `uncovered_pixels.hlsl` and `lighting_tiles.hlsl` are by sanzaru-js, from Bedrock (`420813b`, `GPL-3.0-or-later`).
- `ray_bins.hlsl` is by recompdev, from Tequila (`89c9817`, `GPL-3.0-or-later`), taken from Bedrock.

`fog_cells.hlsl`, `light_cells.hlsl`, `tile_lights.hlsl`, `near_blur.hlsl` and `block_maximum.hlsl` in the same folder are by recompdev, from Tequila 1.1.0 (`156812b`, `GPL-3.0-or-later`). Changed on 2027-01-01: the views and constants are those of our translations.

## Third-party notices

See [`LICENSE`](LICENSE) for the `GPL-3.0-or-later` license text and [`packaging/frontier-launcher/THIRD-PARTY.txt`](packaging/frontier-launcher/THIRD-PARTY.txt) for unmodified redistributable runtime libraries, statically linked open-source libraries (`libdeflate` 1.27 under `MIT`, `libopus` 1.5.2 under `BSD-3-Clause`) and `RenoDX` (`MIT`, Carlos Lopez / `clshortfuse` and contributors).
