# Release

Preview packaging, immutable inventory, checksums and dependency licenses.

From the repository root, install the local dependency closure in a clean Python 3.12 environment and run this owner's tests:

```sh
python -m pip install -e modules/build -e modules/verification -e modules/release
python -m unittest discover -s modules/release/tests -p "test_*.py"
```

The shared checkout command remains `python modules/ci/run.py --profile plan`. Frozen product fixtures and the separately locked Rust qualification harness remain under root `tests/`. No additional CI runner is required.
