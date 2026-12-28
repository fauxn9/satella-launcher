# AMD FidelityFX SDK 2.4.0: 13 files of its shader sources

From <https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK>, tag `v2.4.0`, under the MIT
licence at the head of each file. `crates/larp-gpu/build.rs` compiles two passes of them, which
`crates/larp-gpu/src/fgcar` puts in place of AMD's own in FSR 3.1 frame generation.

Not AMD's: every part marked `LARP`, in these four files.

- `ffx_frameinterpolation.h`, `ffx_frameinterpolation_callbacks_hlsl.h`,
  `ffx_frameinterpolation_common.h`, `ffx_frameinterpolation_disocclusion_mask.h`

They are the patches `fsr3-edge-fade`, `fsr3-car-disocclusion` and `fsr3-car-shadow` of
[Vodka NoMesh LowSpec](https://github.com/sazory28/vodka-nomesh-lowspec) and
[Vodka Legacy](https://github.com/cgz12345/vodka-legacy) (GPL-3.0), and one change made here:
which real frame the car's shadow is drawn from (`LarpStays`, `LarpShade`). The patch's own rule
also held back the road's lines next to the car, which broke up in the made frames.
