# Build

Build configuration and action resolution, immutable Runtime and Forge preparation, host provisioning and build identity.

From the repository root, install the local dependency closure in a clean Python 3.12 environment and run this owner's tests:

```sh
python -m pip install -e modules/build
python -m unittest discover -s modules/build/tests -p "test_*.py"
```

The shared checkout command remains `python modules/ci/run.py --profile plan`. Frozen product fixtures and the separately locked Rust qualification harness remain under root `tests/`. No additional CI runner is required.
