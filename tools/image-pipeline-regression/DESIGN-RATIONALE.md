# Design rationale — Image pipeline regression

## 1. What question are we answering?

Given the same controlled input, edit recipe and qualified execution environment, does a new Greycard build produce the same decoded image as a previously reviewed build? This is a regression question, not a claim that the previous rendering was correct. A test can faithfully preserve a defect; an intentional improvement can legitimately fail. Human review is therefore a design requirement, not a workaround.

The framework prioritizes observable behavior at a public interface, reproducibility, independent output inspection and a clear distinction between changed results and invalid experiments. It is an optional engineering tool, not a new runtime dependency.

## 2. Relationship to the render gate

The existing render gate is an important internal guard. As described in `docs/notes/733-the-render-gate.md` and the implementation in `crates/greycard-engine/src/worker/render_gate.rs` reviewed during design, it constructs deterministic synthetic RAW frames in memory, exercises the engine's render/export walk, and compares small kept RGB8 pictures. It includes Bayer and X-Trans, predefined edits and historical edit migrations. The original note describes 59 cases, typically 96 × 64 pixels, approximately ten seconds and 816 KB of kept pictures. These are historical figures, not current benchmarks. The reviewed implementation uses maximum channel error 2 and mean absolute error 0.02 on the 8-bit scale, with enforcement on Linux x86-64 and separate spread checks for thread/backend variation. Blessing is explicit, tied to processing version or a documented unpinned change, and prohibited in CI.

| Dimension | Internal render gate | External framework |
|---|---|---|
| Entry boundary | In-memory RAW frame | Actual DNG/TIFF file |
| Invocation | Internal engine | Public CLI export |
| Output | Small RGB8 kept picture | Full-resolution RGB16 TIFF |
| Coverage | Predefined edits and migrations | Systematic sampling of selected controls |
| Equality policy | Measured tolerance | Exact decoded samples on qualified platform |
| Expected results | Kept pictures in Git | Approved collections outside Git |
| Frequency | Fast routine guard | Optional extended regression |

The external path adds file reading, decoder and metadata interpretation, preset loading, CLI settings, export encoding and independent output decoding. Conversely, it does not duplicate the render gate's migration coverage or breadth of edit combinations. Both tests are useful precisely because their boundaries differ. Replacing the file-based test with an internal RawFrame call would remove the additional boundary coverage.

## 3. Why controlled synthetic images?

Real photographs are indispensable for assessing photographic quality, but they contain correlated variables: illumination, optics, scene texture, sensor noise and camera processing. Controlled patterns allow a particular stimulus to be located and repeated exactly. A tonal strip isolates a nominal signal; an edge exposes spatial behavior; a neutral patch helps distinguish tonal and color changes. A fixed noise seed prevents random input changes from being mistaken for regressions.

The quadratic ramp allocates more input resolution to low signals, where black-point and quantization behavior can be difficult to observe. The one-stop zones provide a complementary logarithmic sampling of scene-like exposure levels. Neither replaces the other. The endpoint patches make deliberate saturation and black behavior observable. Color, detail and noise patterns are available for future test definitions, but the initial suite does not claim to exercise those controls.

Alternatives considered include a uniform linear ramp (simpler but less dense near black), only real photographs (representative but less controlled), and tiny synthetic images (cheap but limited spatial context). The selected dimensions are a compromise between meaningful spatial patterns and practical runtime/storage. They are full-resolution exports of the generated fixtures, not necessarily full camera sensor resolution.

## 4. Why two independent input formats?

RAW and RGB input do not enter the pipeline with the same representation. A mosaic DNG exercises CFA interpretation, black/white normalization, camera calibration and demosaicing; a TIFF starts with already reconstructed RGB. If a regression appears only in DNG-derived cases, the RAW-specific path becomes a useful investigation lead, not proof of causation. If both formats change, shared processing is a plausible lead. The actual cause still requires investigation.

Generating TIFF by rendering the DNG through Greycard would make the input dependent on the implementation under test. Independent generation avoids that coupling. Shared geometry makes experiments easier to interpret, while separate baselines respect the different color spaces and signal encodings. A camera template provides practical calibration metadata but introduces external dependencies and distribution considerations. A template converted to DNG does not test the original camera's native RAW decoder.

## 5. Why RGB16 and exact decoded equality?

An 8-bit channel has 256 codes; a 16-bit channel has 65,536. Small changes can disappear when quantized to 8 bits. For example, normalized signals 0.5000 and 0.5001 both round to 128 in 8-bit encoding, but round to 32768 and 32774 in 16-bit encoding. This illustrative example is not a measured Greycard result. Downsampling can also average spatial differences away. Full-size RGB16 output preserves more observable differences.

Exact equality is a deliberately conservative policy for a qualified CPU environment. A one-code change is reported rather than dismissed. A tolerance might be appropriate for different hardware or GPU execution, but selecting it requires measured variation and an explicit error budget. Introducing one prematurely could hide small systematic changes. The report provides magnitude and extent so developers can decide whether a difference is meaningful; it does not silently classify small changes as acceptable.

Comparing file bytes alone is too strict in the wrong way: metadata, compression or ICC serialization may differ without changing decoded samples. File hashes establish integrity; decoded comparison establishes sample equality. ICC screening is a separate compatibility check with a sampled tolerance. Exact samples plus sampled ICC compatibility do not prove identical appearance under every color-management transform.

## 6. Why systematic control sampling?

Minimum, default and maximum are useful boundary tests but miss intermediate behavior, including piecewise transitions, rounding and early saturation. Sampling the entire range at regular normalized positions makes intermediate changes observable. Exposure is expressed in EV; +1 EV is a doubling of linear exposure in the idealized model, not a guarantee of doubled encoded output. The test does not assume that rendered brightness is linear in the slider value.

```mermaid
flowchart LR
    A[Smoke: 6 cases] --> B[Regression: 164 cases]
    B --> C[Exhaustive: 804 cases]
```

Smoke verifies basic plumbing; regression balances coverage and cost; exhaustive increases sampling density. These are different levels of evidence, not interchangeable claims. The default is an anchor, not necessarily zero for future controls. Absolute settings and fresh source copies avoid accumulated edits and order-dependent state. Discrete controls need step-aware deduplication. Multi-control interactions and adaptive sampling are not implemented.

## 7. Why CPU first and configuration isolation?

Starting with CPU execution limits backend variation and aligns with Greycard's CPU reference approach. Exact cross-platform or GPU equivalence has not been established. Platform and settings compatibility checks prevent some invalid comparisons, but do not fingerprint every compiler, library or hardware detail. Reproducibility is a qualified property, not a universal promise.

Using the public CLI avoids coupling the test to private Rust APIs and exercises the path a user actually invokes. A fresh HOME/XDG environment, explicit export settings, no sidecars and fresh source copies reduce accidental influence from user preferences or previous edits. They are not a security boundary. The supplied preset is a reviewed starting point, not proof that every omitted setting is neutral; application defaults and effective processing semantics require review.

Python is appropriate for orchestration, manifests, TIFF inspection and numerical comparison. NumPy, tifffile, Pillow and imagecodecs provide independent output inspection without linking the analyser to Greycard's rendering code. The trade-off is an additional environment and dependency lifecycle. The current project declares dependencies but does not lock them; record versions and retain known-good artifacts. No Python dependency is introduced into Greycard's normal build.

## 8. Why explicit approval and frozen inputs?

Automatically accepting the newest output defeats regression testing. The expected result must remain independent of the candidate under examination. The approval operation records a reviewer, reason and time, validates copied artifacts and freezes a complete collection. Subsequent regression reads that collection without updating it. An intentional rendering change should be reviewed and approved into a new collection, with its rationale preserved. Retain the old collection when historical comparison matters.

Regenerating fixtures at every run would similarly allow stimulus changes to mask output changes. The planner freezes actual file and manifest identities. A changed generator, camera template or library version is a separate experimental change requiring review. Checksums detect accidental changes, not malicious rewriting. Keep the baseline and fixtures backed up outside Git; the source repository cannot reconstruct an exact historical collection by itself.

Repeatability and regression answer different questions. Repeatability asks whether the same executable and configuration reproduce results. Regression permits a different executable while requiring compatible test conditions. Neither is a substitute for photographic correctness or independent algorithmic tests.

## 9. Why three result classes?

A failed export, corrupt baseline or incompatible test configuration is not evidence of a changed image. PASS, FAIL and ERROR separate equality, detected mismatch and invalid execution/comparison. ERROR takes precedence because incomplete evidence cannot establish a successful run. Missing output classification depends on the layer at which it is detected; see Architecture for the precise contract. Diagnostic counts and reproduction commands make failures actionable without claiming to diagnose their cause.

## 10. Why external storage and selective evidence?

RGB16 images consume six bytes per pixel before container overhead or compression. The regression plan compares 82 ramp images and 82 zone images: 472,907,776 pixels, or approximately 2.64 GiB of uncompressed RGB sample data per collection. Actual compressed TIFF storage can be much smaller. Exhaustive sampling multiplies the cost. Committing generated images or every run to Git would impose unnecessary history and transfer costs.

Normal regression therefore retains compact reports, not all candidate images. A failing case can be rerun with evidence, including its recipe and logs. This trades immediate availability of every original candidate for reduced persistent storage; nondeterministic failures may not reproduce. Use evidence retention on the original run when investigating suspected nondeterminism. Peak temporary storage still scales with batch size. Explicit maintenance protects evidence and unmarked directories and avoids pretending that age proves abandonment. Concurrent-safe reclamation requires a future locking protocol.

## 11. Why optional integration?

The initial contribution establishes the tool and its contracts without changing the Rust pipeline, render gate, build or CI. A fast internal gate remains appropriate for routine changes. A later CI proposal could run Python unit tests on relevant changes and a full external regression on a controlled schedule, using persistent backed-up fixtures and approved baselines. This requires infrastructure ownership, resource budgets, safe handling of untrusted contributions, and an explicit approval policy. CI must not automatically bless changed output. No such integration is implemented here.

## 12. Future direction and reuse

The existing render gate already provides deterministic CFA generation, Bayer/X-Trans patterns, calibration matrices, black/white levels, noise, hot pixels and simulated blur. Investigate extracting reusable stimulus generation or a dedicated mosaic DNG writer. The existing Greycard DNG writer's ability to write the required CFA metadata has not been established. Suitable reuse could reduce SDK, converter and camera-template dependencies while preserving actual file boundaries and independent output decoding. Do not couple expected output generation to the candidate implementation.

A rights-cleared native RAW corpus would extend coverage to actual camera compression, metadata, active areas and orientation; investigate the existing `GREYCARD_SAMPLES` convention. Add controls incrementally, with explicit recipe mapping, relevant stimuli and reviewed baselines. GPU testing requires a measured tolerance policy. Effective processing-version verification, dependency locking, concurrent-safe maintenance and per-case scratch reclamation are further opportunities. These are proposals, not implemented features.

## 13. Decision summary

The framework intentionally favors controlled, inspectable experiments over broad but ambiguous claims. Its first milestone is narrow: file-based CPU Exposure regression with exact RGB16 comparison. The qualification evidence in [TESTING.md](TESTING.md) demonstrates the infrastructure and the tested paths, not all image processing behavior. The [architecture](ARCHITECTURE.md) documents the actual contracts and limitations that future extensions must preserve.
