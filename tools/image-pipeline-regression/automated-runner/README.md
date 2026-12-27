# Automated runner

Requires the shared common validation modules and Python environment. Uses the Greycard CLI with a frozen plan (schema 0.7). Default smoke executes six existing cases (−1, 0, +1 EV on DNG and TIFF tonal ramps). No reference files are modified. Reference TIFFs are local data excluded from Git and require independent backup; Git alone cannot restore them.

Run with `python automated-runner/run.py runs/exposure-plan/test-plan.json fixtures/regression-v06 runs/exposure-smoke --greycard /absolute/path/to/greycard`.

The smoke preset uses the previously observed version 10 light section. It is provisional: the current CLI schema, RAW defaults, settings isolation and effective processing settings require local confirmation. Do not approve these exports as regression baselines. Full execution (`--full`) requires an explicitly reviewed Greycard `.gcp` baseline containing the light section. The runner does not verify the semantic completeness of that preset. Each case uses a fresh source copy, CPU export and no sidecars. Outputs, logs, recipes and execution JSON are retained; failed runs are not overwritten.

## Repeatability verification

Run `python -m unittest discover -s automated-runner -v` from the framework root.
Tests use a simulated CLI and small RGB16 TIFFs; they do not require Greycard.

Verify two completed runs with `python automated-runner/verify.py runs/exposure-baseline-smoke runs/exposure-baseline-repeat`.
This checks matching execution provenance, frozen plans, baseline contents, recorded export checksums, TIFF validity, recipe preservation and exact decoded primary pixel equality. Exit 0 means pass, 1 means recipe/pixel mismatch, 2 means invalid input or execution error. Older smoke reports without baseline hashes are supported; new runs record baseline hash and preset/processing versions.

Full run: append `--full --baseline baselines/regression-baseline-v1.gcp` to the runner command and use a fresh output directory. Outputs are not automatically approved references.

Limitations: isolated HOME/XDG directories and fresh source copies are not an OS sandbox. The simulated CLI checks the isolation contract, not Greycard's internal interpretation. Omitted preset settings depend on Greycard defaults. ICC compatibility uses sampled screening, not exact profile equivalence. Repeatability across hardware/backends is not established. Reference TIFFs require separate local storage and backup.
