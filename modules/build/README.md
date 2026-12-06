# Build

Immutable Runtime and Forge source preparation, build identity.

From the repository root, install the local dependency closure and run this owner's tests:

```sh
python -m pip install -e modules/build
python -m unittest discover -s modules/build/tests -p "test_*.py"
```

The shared checkout command remains `python modules/ci/run.py --profile plan`. Root Rust/CAD integration harnesses and frozen fixtures remain in their current paths for this initial structural change.
