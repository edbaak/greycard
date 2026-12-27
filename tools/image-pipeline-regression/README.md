# Greycard Image Pipeline Regression Framework

Optional external CPU regression tests. No changes to Greycard's build or CI. Run from this directory with Python 3.12 or later.

```sh
python3 -m venv .venv
source .venv/bin/activate
python install-dependencies.py
```

Reuse existing v0.6 fixtures or generate them (see fixture-generator/README.md). Set `DNG_FIXTURE_BACKEND` to the absolute SDK executable path when generating. A reviewed preset is required; the supplied preset was created against an earlier Greycard build and must be checked against the current CLI.

```sh
python test-planner/plan.py generate fixtures/regression-v06 runs/exposure-plan
python automated-runner/run.py runs/exposure-plan/test-plan.json fixtures/regression-v06 runs/initial --greycard /absolute/path/to/greycard --baseline baselines/regression-baseline-v1.gcp --full
```

Review the initial exports and recipe settings before explicitly approving them. Approval is not proof of photographic correctness.

```sh
python analyser/analyse.py --mode approve --input runs/initial --output runs/approved-v1 --reviewer 'Reviewer name' --reason 'Reviewed initial baseline'
```

After confirming the approved collection and backing it up, manually remove the initial staging run if no longer needed. Never remove the approved collection. Store fixtures and approved images outside Git.

Normal regression (fresh report directory each time):

```sh
python run-regression.py runs/approved-v1 fixtures/regression-v06 reports/run-001 --greycard /absolute/path/to/greycard
```

Exit 0 PASS, 1 FAIL, 2 ERROR. Reports contain JSON and Markdown, frozen plan, preset, execution metadata and reproduction commands. Candidate images and isolated execution directories are removed by default, including on ordinary errors and KeyboardInterrupt. `--case automated/dng__tonal_ramp__exposure__p020pct --keep-evidence` selects one case and retains its candidate artifacts under the report directory. Use the exact ID from the report. Replace the reproduction command's `<new-report-directory>` placeholder with a fresh path. The approved reference image remains in the approved collection.

The low-level runner intentionally retains its output for baseline creation and repeatability verification; it is not the normal regression entry point. Report and abandoned scratch maintenance is explicit, with a dry run by default. Stop all framework jobs and their child processes before applying either command. Only marked report-only directories are eligible; evidence and older unmarked reports are excluded. Scratch recovery requires a framework marker and at least 24 hours of age; age alone does not prove a process is dead.

```sh
python maintenance.py reports reports --retain 30
python maintenance.py reports reports --retain 30 --apply
# Use the actual temporary parent (e.g. a dedicated TMPDIR).
python maintenance.py scratch /absolute/path/to/scratch
python maintenance.py scratch /absolute/path/to/scratch --apply
```

Forced termination or power loss can leave temporary directories; automatic concurrent-safe orphan deletion is not implemented. Peak temporary disk use still scales with the batch size. Do not run concurrent jobs with the same output path. The framework is not a security sandbox.

## Tests

```sh
for d in fixture-generator test-planner automated-runner analyser; do
  python -m unittest discover -s "$d" -v || break
done
python analyser/acceptance_regression.py
```

Optional DNG tests need `DNG_TEST_TEMPLATE`; real SDK and Greycard qualification must be performed separately. The initial supported control is Exposure (164 regression or 804 exhaustive cases). See ARCHITECTURE.md and DESIGN-RATIONALE.md.
