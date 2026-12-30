# §1085. Fujifilm DR200 and DR400 recipes in Camera Match (2026-12-27)

§901 gave Fujifilm custom recipes with 20 or more frames their own
Camera Match group, restricted to DR100 frames so lifted curves would
not be fitted before `camera_match::measure()` applied `Edit::lift`.
§890 then wired `Edit::lift` into `measure()`, `lay()`, and `pairs_at()`,
so every lifted frame is measured through the same shifted exposure
baseline and highlight shoulder that the editor uses when it opens.

For shooters whose custom recipes are mostly shot at DR200 or DR400
(issue 947: 71% of a 3,159-frame GFX 50R library across 24 recipes),
restricting `CameraStyle::recipe` to DR100 left all of those recipes
in the base simulation group as unfixed frames. When the base group
had fewer than 20 fixed frames, `sample()` fell back to mixing frames
from different recipes into the plain simulation look.

## Why DR stays out of the look name

Measured on Fujifilm X-H2 `.RAF` frames under 0.15.0 and on Fujifilm
GFX 50R `.RAF` frames (issue 947, `@farewell-ladmin`) with `Edit::lift`
active, consistent with the earlier 18-frame GFX 100S II DR400 check
(0.06 stops under the camera JPEG with sd 0.07):

- **Same-scene 7-shot F9 set on X-H2** (`Reala Ace`, `Color +2, Chrome
  Weak, Chrome Blue Weak, Highlight -0.5, Shadow -0.5`): with
  `Edit::lift` applied (`0`, `+1`, `+2` EV), `DR Auto → 100`
  (`DSCH2819`), `Manual DR100` (`DSCH2820`), `Manual DR200`
  (`DSCH2821`), and `Manual DR400` (`DSCH2822`) land at close
  `--measure-baseline` residuals (`-0.28` to `-0.47` stops, NCC
  `0.993`). Under per-frame median alignment, `DR Auto → 100`,
  `Manual DR200`, and `Manual DR400` track within `0.002` Oklab ΔE
  (`0.0295` / `0.0313` / `0.0309`) with highlights (`L > 0.80`) within
  `0.005` Oklab L (`-0.0072` / `-0.0036` / `-0.0019`) and chroma
  difference `0.0026`–`0.0030`. `Manual DR100` (`DSCH2820`) initially
  read higher (`0.0371`, highlights `-0.0957`) only because ~0.18 stops
  brighter ambient sky pushed 684 smooth sky blocks past the script's
  `0.97` JPEG clip cutoff (`j=684` vs. `0`/`1` on the other three),
  shrinking the `L >= 0.80` share from over 50% to 23% and flipping the
  bimodal median from `-0.16..-0.23` EV to `-0.65` EV; evaluated at a
  common `-0.20` EV alignment, all four track together in shadows
  (`+0.0215` / `+0.0230` / `+0.0216` / `+0.0188` L) and midtones
  (`+0.0518` / `+0.0557` / `+0.0546` / `+0.0535` L), with highlights
  rising mildly from DR100 to DR400 (`-0.0160` / `-0.0089` / `-0.0055`
  / `+0.0036` L). By contrast, D-Range Priority Weak and Strong shift
  exposure by an extra `-0.4` to `-0.95` stops and lift shadows by
  `0.07`–`0.17` Oklab L, confirming D-Range Priority belongs in its
  own group.
- **Multi-shoot X-H2 Astia recipe cross-test** (50 frames evaluated
  through an existing 40-frame DR100-fitted `.cube` look): Manual
  DR100 (`0.0225`), Manual DR200 (`0.0188`), DR Auto → 200 (`0.0166`),
  and Manual DR400 (`0.0296`) all track closely; a DR100-fitted matrix
  vs. a DR400-fitted matrix on the 18 DR400 frames differed by only
  `0.0020` Oklab ΔE (`0.0329` vs. `0.0309`, chroma `0.0001`).
- **Multi-shoot GFX 50R `--match-compare` check** (issue 947,
  `@farewell-ladmin`: 120 Manual DR frames across Classic Chrome
  DR100/200/400 and Classic Neg. DR100/400, plus 72 DR Auto frames on
  Provia Auto → 100, Auto → 200, and Manual DR100):
  - Mixing all DRs in one pooled fit moved held-out Oklab ΔE by at
    most `0.0025` against DR-split fits, with signed highlight `ΔL`
    (`L > 0.80`) within `0.010`–`0.013` L.
  - Under the **DR100-first** rule implemented here (fitting on DR100
    alone once 20 or more DR100 frames exist), DR100 frames stay
    identical to before; lifted DR200/DR400 frames stay close in ΔE
    (`+0.0005` to `+0.0017` per channel on Classic Chrome and Provia,
    `+0.0055` on the noisier Classic Neg. night set), while lifted
    highlights (`L > 0.80`) come out `+0.015` to `+0.020` Oklab L
    brighter per channel on some recipes than their own split fit
    (`-0.008` to `+0.001` L under AgX on Classic Chrome and Provia).
    That small highlight lift on DR200/DR400 is an accepted tradeoff
    for keeping DR100 fits untouched and avoiding separate DR look
    files.

Pooling lifted DR200 and DR400 frames into the same recipe group avoids
multiplying look files by up to three per recipe for shooters whose DR
changes with ISO, while keeping DR100 look filenames untouched.

## The rule

- `fujifilm_from_note()` populates `CameraStyle::recipe` on lifted
  DR200 and DR400 frames—both Manual (`DynamicRangeSetting` `1` or
  absent with `DevelopmentDynamicRange` `200` or `400`) and DR Auto
  (`DynamicRangeSetting` `0` with `AutoDynamicRange` `200` or
  `400`)—using the exact same canonical suffix as DR100 (no DR prefix).
  Wide modes (`512`, `513`), DR Auto with missing or unrecognized
  `AutoDynamicRange`, D-Range Priority (`Weak`, `Strong`, unknown),
  and neutral frames keep `recipe = None`.
- `StyleFrame` exposes the existing `files.lift` column (no new SQLite
  column), and `Surveyed::Styled` carries `lifted: bool` from
  `probe.exposure_lift`.
- `camera_match::split_recipes()` counts frames per recipe across
  DR100 and lifted DR200/DR400 frames together. When a recipe reaches
  `MIN_FRAMES` (20), each frame splits into `"{style}, {recipe}"` with
  `frame.fixed = !lifted` (`true` for DR100, `false` for lifted
  DR200/DR400). `sample()` then naturally prefers DR100 frames when 20
  or more exist (leaving DR200/DR400 out of the sample without leaving
  them in the base simulation group) and fills from lifted DR200/DR400
  frames of that same recipe otherwise.
- Neutral DR200/DR400 frames remain `fixed = false` in the base
  simulation group, matching the same DR100-first rule.

## Library migration and fit version

- Library schema bumps from 43 to 44 (`FUJI_DR_RECIPES_FROM = 43`),
  zeroing `style_read` on unfixed `.raf` rows (`style_fixed = 0`) so
  already-indexed DR200/DR400 frames learn their `style_recipe` on the
  next pass without touching already-fixed rows or `lift`.
- `FIT_VERSION` stays at `5` (already bumped on unreleased master by
  §1063, which already allows a 0.16.0 fit to replace a 0.15.0 look
  fitted from fewer or mixed frames).
