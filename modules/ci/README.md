# Ci

CI configuration, action orchestration and runner provisioning.

From the repository root, install the local dependency closure and run this owner's tests:

```sh
python -m pip install -e modules/build -e modules/verification -e modules/release -e modules/ci
python -m unittest discover -s modules/ci/tests -p "test_*.py"
```

The shared checkout command remains `python modules/ci/run.py --profile plan`. Root Rust/CAD integration harnesses and frozen fixtures remain in their current paths for this initial structural change.
