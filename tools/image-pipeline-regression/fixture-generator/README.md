# Fixture generator v0.6

Generate five synthetic Bayer DNGs and five independent 16-bit sRGB RGB TIFFs:

```sh
python install-dependencies.py  # from framework root
python fixture-generator/generate.py input/zone_05.NEF fixtures/regression-v06
```

The output directory must not exist. Existing files are never overwritten. A failed run retains validation.log; use a fresh directory for retry. Both sets are staged before publication. The DNG backend uses shared synthetic patterns. Its native RAW conversion requires Adobe DNG Converter (DNG_CONVERTER override); existing mosaic DNG input also works. The Adobe SDK dng_validate executable must be supplied as an absolute path via DNG_FIXTURE_BACKEND. No SDK rebuild required.

## Fixtures

| Name | Cropped width × height | Pattern |
|---|---|---|
| tonal_ramp | 4096 × 1024 | 256 quadratic linear signal steps |
| tonal_zones | 1536 × 1024 | 11 one-stop zones plus black and white |
| color_patches | 1536 × 1024 | 24 synthetic RGB stimuli |
| detail_patterns | 3072 × 2048 | edges, bars, checkerboards |
| noise_patches | 3072 × 2048 | 12 seeded noise patches |

The shared patterns define geometry and nominal stimuli. DNG uses camera calibration and a 16-pixel CFA-aligned replicated border; TIFF uses linear sRGB stimuli and the standard sRGB transfer function, rounded to uint16, with an embedded LittleCMS sRGB ICC profile. TIFF is not rendered from DNG. Camera RGB and sRGB are not equivalent color spaces. Zone X is 90% of neutral maximum, Zone V is nominal reflectance only. Noise is independent Gaussian RAW-code noise for DNG and independent linear RGB noise (sigma 0,4,16,64 divided by 65535) for TIFF; these are not equivalent physical noise models. Neither is a measured camera model.

DNG supports rectangular 2x2 RGB Bayer, integer black/white levels and positive AsShotNeutral; spatial corrections, linear DNG and X-Trans are unsupported. Selected calibration tags are retained; spatial opcodes, gain maps, original noise profile, private data and old previews are omitted. Check camera profile licensing before distribution.

## Manifests and validation

Root manifest.json indexes ten images and their per-image manifests using format-qualified IDs. DNG submanifest retains v0.5 schema for compatibility; TIFF submanifest uses v0.6. Patch crop_rect is half-open [top,left,bottom,right]; crop is [top,left,height,width]. Pixel hashes refer to decoded uint16 arrays (DNG includes padding). TIFF ICC and file hashes are also recorded. DNG round-trip is checked using SDK Stage 1; TIFF is read back and compared exactly. ICC profile generation depends on installed Pillow/LittleCMS version. Noise reproducibility should be checked when changing NumPy versions.

## Tests

```sh
cd fixture-generator
DNG_TEST_TEMPLATE=/path/to/zone_05.dng python -m unittest -v
```

Optional DNG_TEST_REFERENCE points to compatible historical DNG manifests. Tests simulate SDK publication; real SDK and Greycard acceptance must be run locally. Original photographs and existing fixtures remain untouched.
