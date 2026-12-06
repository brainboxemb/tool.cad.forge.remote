# CI

CI orchestration, dispatch, runner setup and reporting; the direct shared workflow scripts remain here.

From the repository root, install the local dependency closure in a clean Python 3.12 environment and run this owner's tests:

```sh
python -m pip install -e modules/build -e modules/verification -e modules/release -e modules/ci
python -m unittest discover -s modules/ci/tests -p "test_*.py"
```

The shared checkout command remains `python modules/ci/run.py --profile plan`. Frozen product fixtures and the separately locked Rust qualification harness remain under root `tests/`. No additional CI runner is required.

The local controller supports `python -m buildctl.checks --module ci` and `python -m buildctl.checks --style`. The checkout launcher requires `python -m pip install -r requirements-build.txt` before running the maintained tooling checks.
