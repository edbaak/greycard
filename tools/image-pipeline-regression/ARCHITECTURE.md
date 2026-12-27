# Architecture — Image pipeline regression

## 1. Purpose and boundaries

The framework detects changes in the observable output of Greycard's public CPU export interface. It treats the application as a black box: controlled files and edit recipes enter, decoded RGB16 samples leave. It complements internal unit tests and the render gate; it neither replaces them nor determines whether a photograph is aesthetically correct. The initial executable test definition covers Exposure only. Other fixture families are available for future controls, not evidence that those controls are already tested.

The design separates stimulus generation, case definition, execution, approval, comparison, and retention. Each boundary has an inspectable artifact. A developer can repeat an experiment without regenerating its stimuli or silently changing its expected result.

## 2. Component and data flow

```mermaid
flowchart TD
    G[Fixture generator] --> F[Persistent DNG and TIFF collection]
    F --> P[Test planner]
    D[Control definition] --> P
    P --> R[Automated runner]
    F --> R
    S[Reviewed preset] --> R
    R --> CLI[Greycard CPU export]
    CLI --> V[Independent TIFF validation]
    V --> E[Candidate exports and execution record]
    E --> A[Explicit human review and approval]
    A --> B[Approved collection outside Git]
    E --> C[Regression analyser]
    B --> C
    C --> O[JSON and Markdown reports]
    O --> K[Optional retained evidence]
```

Approval is a separate operation, not an automatic branch of a normal regression run. A normal run uses the plan and preset already frozen in the approved collection.

| Component | Implementation | Responsibility |
|---|---|---|
| Generator | `fixture-generator/` | Deterministic stimuli, format encoding, manifests and round-trip checks |
| Planner | `test-planner/plan.py` | Sample control values and freeze fixture identities |
| Runner | `automated-runner/run.py` | Isolate configuration, export and validate candidates |
| Repeatability | `automated-runner/verify.py` | Compare two runs of the same executable and configuration |
| Approval and regression | `analyser/regression.py` | Freeze reviewed outputs, check compatibility and compare |
| Numerical comparison | `analyser/comparison.py` | Exact RGB16 sample equality and diagnostic statistics |
| Shared validation | `common/` | TIFF page selection, ICC screening, luminance and SHA-256 |
| Orchestration | `run-regression.py` | Temporary candidate lifecycle, reporting and selective reruns |
| Maintenance | `maintenance.py` | Explicit retention and abandoned scratch recovery |

## 3. Controlled image stimuli

Five pattern families are generated in each of two formats. The nominal geometry is shared, but camera RGB and linear sRGB are not interchangeable. A DNG output is compared to its own approved DNG-derived output, not to the corresponding TIFF-derived output.

| Pattern | Cropped dimensions | Stimulus | Intended diagnostic use |
|---|---|---|---|
| Tonal ramp | 4096 × 1024 | 256 vertical strips, quadratic signal spacing | Tone response, endpoints, subtle changes |
| Tonal zones | 1536 × 1024 | Eleven one-stop zones plus black and white | Exposure response across stops |
| Color patches | 1536 × 1024 | 24 synthetic RGB patches | Future color and neutrality tests |
| Detail patterns | 3072 × 2048 | Edges, bars and checkerboards | Future detail and spatial processing tests |
| Noise patches | 3072 × 2048 | Three signal levels × four noise levels | Future noise and detail tests |

### 3.1 Tonal ramp and zones

The ramp uses normalized linear signal `L(i) = (i/255)^2`, for i = 0 through 255. Each strip is 16 pixels wide. Quadratic spacing provides finer stimulus resolution near black than uniform linear spacing. Integer quantization can merge neighboring dark RAW levels; 256 nominal strips do not guarantee 256 distinct sensor codes.

| Strip index | 0 | 64 | 128 | 192 | 255 |
|---|---:|---:|---:|---:|---:|
| Linear signal | 0 | 0.0630 | 0.2520 | 0.5669 | 1 |

Illustrative input curve (not measured Greycard output):

```mermaid
xychart-beta
    title "Quadratic ramp stimulus"
    x-axis [0, 64, 128, 192, 255]
    y-axis "Normalized linear signal" 0 --> 1
    line [0, 0.0630, 0.2520, 0.5669, 1]
```

The zone image uses `L(z) = 0.9 × 2^(z−10)` for zones 0–10. Its upper three quarters contain the eleven strips; the lower quarter contains black and white endpoint patches. Zone V has signal 0.028125, not 0.18. The nominal 18% reflectance label is a convention, not a calibrated scene reflectance or display brightness. Zone X leaves headroom below the neutral maximum. Endpoint patches deliberately test the boundaries independently of the zone series.

### 3.2 Color, detail and noise

Color stimuli include primary and secondary colors, intermediate colors and six neutral levels. They are not a measured color target. The detail image contains two slanted edges, bars of periods 2, 4, 8 and 16 pixels, a four-pixel checkerboard and a low-contrast checkerboard. Near the CFA sampling limit, demosaicing can introduce color artifacts; such a pattern is a useful stress stimulus, not a promise of perfect reconstruction.

Noise uses PCG64 with seed 20261226, three levels (0.02, 0.18, 0.65), and sigma values 0, 4, 16, 64. RAW noise is added in sensor-code units and clipped to black/white levels; TIFF noise is added independently in linear RGB with sigma divided by 65535 before encoding. These are controlled Gaussian stimuli, not equivalent physical sensor models. NumPy version is recorded; retain generated files rather than assuming future library versions reproduce every byte.

### 3.3 DNG representation

The DNG backend accepts a supported mosaic DNG template or converts a native RAW template using Adobe DNG Converter. The Adobe DNG SDK `dng_validate` executable is supplied externally via `DNG_FIXTURE_BACKEND`. The generator uses camera calibration, black and white levels, CFA layout and positive AsShotNeutral to encode synthetic samples. It supports rectangular 2×2 RGB Bayer mosaics with integer black/white levels, not X-Trans or linear DNG. A 16-pixel CFA-aligned replicated border surrounds the crop. Selected calibration metadata is retained; spatial opcodes, gain maps, original noise profile, private data and old previews are omitted. SDK Stage 1 round-trip validation checks the generated samples. The source template is not modified.

### 3.4 TIFF representation

TIFF is generated independently, not by developing the DNG. Linear sRGB samples are encoded using the standard transfer function, rounded to unsigned 16-bit codes, and written with an embedded LittleCMS sRGB profile. For linear L, encoded S is `12.92 × L` at L ≤ 0.0031308, otherwise `1.055 × L^(1/2.4) − 0.055`. Quantization is to the range 0–65535. Read-back checks decoded samples exactly. This isolates RGB input processing from CFA reconstruction and camera calibration.

### 3.5 Fixture contract

The master `manifest.json` (v0.6) indexes ten format-qualified IDs. Per-image manifests describe geometry, patches and hashes. DNG submanifests retain schema v0.5. Crop is `[top,left,height,width]`; patch crop rectangles are half-open `[top,left,bottom,right]`. DNG pixel hashes include padding; TIFF hashes describe decoded RGB samples. The planner freezes actual file hashes as well as manifest hashes. Both format sets are staged before publication; use a fresh output directory after failure. See [fixture generator](fixture-generator/README.md) for commands and prerequisites.

## 4. Systematic test planning

`exposure.json` declares minimum −5 EV, default 0 EV, maximum +5 EV, no discrete step, and four fixtures (the two tonal patterns in both formats). The planner uses Decimal arithmetic and samples percentages on either side of the declared default. For signed percentage p, the requested value is `default + p/100 × (default−minimum)` on the negative side and `default + p/100 × (maximum−default)` on the positive side. If a step is specified, values are rounded onto the minimum-anchored grid and duplicate actual values removed, preferring boundaries and default. The generic sampling algorithm supports asymmetric ranges and endpoint defaults; the runner itself currently accepts only Exposure.

| Profile | Sampling | Values per fixture | Total cases |
|---|---|---:|---:|
| Smoke | Existing −1, 0, +1 EV cases on two ramps | 3 | 6 |
| Regression | 5% on each side; 0.25 EV spacing | 41 | 164 |
| Exhaustive | 1% on each side; 0.05 EV spacing | 201 | 804 |

Smoke is a runner selection, not a separate planner profile. A case such as `automated/dng__tonal_ramp__exposure__p020pct` represents +1 EV. The percentage is a normalized control position, not an EV value or percentage brightness change. `test-plan.json` schema 0.7 freezes the definition, profile, master manifest checksum, input paths and checksums, crop, case IDs, requested and actual values, units and output paths. The planner's verify command checks expected TIFF filenames, missing, unexpected and empty files; it is not pixel validation.

## 5. Execution contract

The runner validates the plan and selected fixture identities before exporting. It resolves the executable, hashes it, records its reported version, and checks its hash again after successful execution. Each case copies its input into a fresh directory and verifies the copy. The recipe is a deep copy of the reviewed preset with a case-specific name and absolute exposure value. No cumulative edits are applied. The runner checks for the light section but does not establish semantic completeness of the preset.

```mermaid
sequenceDiagram
    participant R as Runner
    participant F as Frozen inputs
    participant G as Greycard CLI
    participant V as TIFF validator
    R->>F: Verify hashes and copy source
    R->>R: Create case recipe and record command
    R->>G: Export with isolated settings and CPU
    G-->>R: TIFF and process exit status
    R->>V: Validate dimensions, RGB16, orientation, ICC
    V-->>R: File hash and image metadata
    R->>R: Record result and remove source copy
```

The command is `greycard export SOURCE TARGET --preset RECIPE --no-sidecars --cpu --on-exists overwrite`. The output directory must be new. HOME and XDG configuration/data/cache paths point into the run directory. The seeded settings select full-size TIFF16, sRGB with embedded profile, no output sharpening, metadata, mark or border, and no lens-on-new. This is configuration isolation, not an OS security sandbox. Export timeout is 180 seconds per case; version query timeout is 30 seconds. Cases run sequentially, although Greycard can use multiple CPU threads internally.

`execution.json` records the frozen plan/preset hashes, platform, backend, settings, preset and recorded processing versions, executable path/hash/version, timestamps, commands, case status and validation metadata. It is updated through temporary-file replacement. The low-level runner retains recipes, logs, environment and outputs, including partial evidence on ordinary failure. A successful export is not an approved reference.

## 6. Independent output validation

The shared TIFF reader requires one unambiguous primary image. Explicitly reduced auxiliary top-level pages are allowed only if smaller in both dimensions and not masks. It checks RGB photometric interpretation, three channels, unsigned 16-bit samples, expected cropped dimensions and top-left orientation (or absent orientation tag). Planar samples are normalized to H × W × 3. Auxiliary contents and nested SubIFDs are not comprehensively validated.

ICC screening transforms a grid of 1,000 RGB8 samples to sRGB using LittleCMS and requires maximum error no greater than two 8-bit codes. It records profile description, hash and grid error. This is a screening threshold for profile compatibility, not a pixel-comparison tolerance or proof of identical color transforms. Mean linear luminance is recorded using inverse sRGB transfer and weights 0.2126, 0.7152, 0.0722; it is diagnostic only.

## 7. Approval and integrity

A reviewed full non-provisional run is eligible for approval. The analyser checks the inventory, plan and preset hashes, execution records, recipes, file checksums and decoded images. It copies the required artifacts into a staging directory and publishes a new approved collection with `approval.json` (reviewer, reason, UTC time, status) and `SHA256SUMS`. The approved collection includes plan, preset, execution record, recipes and images; it does not include all runner logs or environment files. The checksum manifest covers the archived files other than itself.

```mermaid
flowchart TD
    R[Completed full run] --> H[Human review of outputs and settings]
    H --> A[Explicit approve command]
    A --> V[Validate copied inventory and pixels]
    V --> B[New approved collection]
    B --> T[Read-only input to later regression]
    T --> P[PASS / FAIL / ERROR report]
    P --> I[Investigate changes]
    I --> H
```

There is no automatic approval on PASS or FAIL. The final arrow denotes a deliberate new review and approval, not a mutation of the existing collection. Checksums detect accidental corruption and inventory drift; they are not signatures or protection against a party rewriting both data and hashes. Filesystem immutability and backups are operator responsibilities.

## 8. Regression and repeatability

Regression first verifies the approved inventory and checks candidate plan equality, baseline hash, backend, platform, settings, preset version and recorded processing version. Executable identity may differ, because detecting changes across builds is the purpose of regression. Repeatability verification separately requires matching executable identity and execution provenance. Platform matching is a conservative guard, not a complete hardware or library fingerprint.

For each matching case the analyser verifies file hashes, decodes the primary images and compares all three unsigned 16-bit channels at every pixel. Differences are calculated in floating point to avoid unsigned subtraction wraparound. A pixel differs if any channel differs. Statistics include differing pixel/channel counts, percentage, maximum absolute error, MAE, RMSE, per-channel MAE and signed mean. No numerical threshold is applied to pixel equality. TIFF bytes may differ while decoded samples remain identical.

| Status | Meaning | Exit |
|---|---|---:|
| PASS | All compared decoded samples equal | 0 |
| FAIL | Valid comparison detects a mismatch, missing candidate image or incompatible candidate representation | 1 |
| ERROR | Invalid collection, integrity/compatibility failure, execution or decoding error | 2 |

ERROR takes precedence over FAIL. A missing image with an otherwise complete execution record can be FAIL at the comparison layer; an export failure or invalid output detected by the runner is ERROR. A missing execution record is ERROR. These distinctions prevent an infrastructure failure from masquerading as an image regression.

## 9. Normal run and storage lifecycle

`run-regression.py` creates a unique temporary directory, marks ownership, verifies the approved reference and executes its frozen plan. It writes `report.md` and `regression.json` to a fresh report directory disjoint from the fixtures and reference. JSON includes provenance, frozen plan/preset content, execution metadata when available, and reproduction commands. Report paths may be machine-specific; reports are local artifacts. `--case` selects an exact case ID while retaining the full frozen plan; all approved checksums are still verified. Partial runs cannot be approved as full collections.

By default the temporary candidate batch is removed on scope exit, including ordinary exceptions and KeyboardInterrupt. `--keep-evidence` moves available candidate artifacts into the report. The reference stays in its approved collection. The low-level runner is intentionally different: it retains exports for approval or repeatability. Peak scratch space scales with batch size, not just one image.

Maintenance is explicit and dry-run by default. Report pruning considers only directories containing exactly the two regular report files, with matching owner, recognized status and no retained evidence. It retains the newest configured number of eligible reports by JSON modification time (minimum one). Scratch pruning requires the expected name prefix, a regular non-symlink ownership marker and marker age of at least 24 hours. Neither age nor marker proves a process is dead. Stop all framework jobs and children before applying maintenance. SIGKILL, power loss and disk failure may leave incomplete reports or scratch. No concurrent-safe deletion or automatic retention is implemented.

## 10. Extensibility and limitations

Adding a control requires a definition, appropriate fixtures, explicit recipe mapping and validation, tests, and reviewed baselines. A new JSON definition alone does not extend the current Exposure-only runner. Native RAW, GPU, cross-platform equivalence, dependency locking, automatic baseline migration, independent effective processing-version queries, and per-case scratch reclamation are future work. The recorded processing version comes from the preset; omitted settings depend on application defaults. A wrapper checksum identifies the wrapper rather than its delegated binary. Review the actual CLI behavior and preserve dependencies, fixtures and executable for reproducibility.

See [design rationale](DESIGN-RATIONALE.md) for the reasoning behind these boundaries, [testing](TESTING.md) for evidence and [README](README.md) for operation.
