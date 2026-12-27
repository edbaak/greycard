# Testing and qualification

Run the component suites separately from the framework root (see README.md). The fixture tests optionally use `DNG_TEST_TEMPLATE`; their SDK publication test simulates SDK calls. The runner and lifecycle tests use simulated CLI executables. CLI acceptance tests exercise approval and comparison with small synthetic TIFF collections. These tests do not replace real Greycard export qualification.

## Local qualification (developer-reported, macOS arm64, December 2026)

- Greycard 0.15.0 (5e87b83): six smoke exports, then 164 full CPU exports in 85.3 seconds (179 MiB reported by du).
- Explicitly approved infrastructure baseline; independent regression: 164 PASS, zero FAIL/ERROR. Report-only output: 440 KiB.
- Selected case with evidence: PASS, 1.756 seconds, 4.2 MiB. Selected case without evidence: PASS, 76 KiB, designated scratch parent empty. Approved manifest verified.
- Controlled +0.1 EV override via executable wrapper: FAIL, 2,932,739 differing pixels, exit 1, no evidence retained, scratch parent empty. Wrapper checksum identifies the wrapper, not its delegated executable.
- After storage maintenance changes: 58 automated tests passed on macOS, including template-dependent tests, and again in a fresh virtual environment. Full regression against the original approved baseline: 164 PASS, zero FAIL/ERROR, 88.04 seconds.
- Report retention dry run and deletion selected only the older eligible report; legacy reports and retained evidence were preserved. Scratch maintenance removed only a simulated marked 48-hour-old directory; recent, invalid-marker and unrelated directories were preserved. No actual forced-kill recovery test was performed.

These results qualify the infrastructure, not photographic correctness. No cross-platform pixel equivalence, GPU coverage or native camera RAW corpus is established.

## Final qualification and upstream exercise

The final maintenance update added a safety test for nonregular ownership markers and corrected validation messages. The developer reported all 59 automated tests passing on macOS arm64; the corresponding Linux qualification also reported 59 passes. The suite comprises 10 fixture tests, 7 planner tests, 22 runner/lifecycle/maintenance tests, 12 analyser tests and 8 CLI acceptance tests. Template-dependent tests require a suitable local DNG. Simulated tests do not establish actual SDK or CLI behavior.

The approved infrastructure baseline was created using Greycard 0.15.0 (5e87b835). After fast-forwarding 63 upstream commits to f76559e7, a new release build completed and the unchanged approved collection was used for a full regression. Developer-reported result: 164 PASS, 0 FAIL, 0 ERROR, 108.42 seconds elapsed, evidence not retained. This demonstrates equality of the tested decoded RGB16 outputs across those revisions, not equivalence of all processing operations. No baseline regeneration was required.

## Test strategy and failure investigation

| Layer | Purpose | Evidence |
|---|---|---|
| Fixture tests | Geometry, patterns, encoding and publication contracts | Synthetic arrays and optional template tests |
| Planner tests | Sampling, rounding, identities and inventory | Deterministic definitions and fixtures |
| Runner tests | CLI contract, settings, errors and lifecycle | Simulated executable and small TIFFs |
| Analyser tests | Equality, mismatch and integrity handling | Controlled RGB16 collections |
| CLI acceptance | End-to-end approval and comparison exit behavior | Real Python CLI invocation |
| Local integration | Actual SDK and Greycard export behavior | Developer-run qualification above |

A PASS establishes equality under the tested conditions. For FAIL, inspect the case statistics and rerun the exact case with `--keep-evidence`; compare recipes, settings and images before deciding whether the change is intentional. For ERROR, inspect execution status, input hashes, compatibility and logs; do not treat it as an image-quality result. Preserve the original approved collection throughout investigation. For suspected nondeterminism, retain evidence on the original run rather than relying solely on a later rerun.

## Maintenance and reproducibility limitations

Explicit maintenance requires all jobs and child processes to stop. No concurrent-safe automatic deletion, dependency lock or independent effective-process query is implemented. The preset and platform must be reviewed before approving a new baseline. Record dependency versions and keep the executable, fixtures and approved collection independently backed up for reproducibility.
