# Release

Preview packaging, immutable inventory and dependency licenses.

From the repository root, install the local dependency closure and run this owner's tests:

```sh
python -m pip install -e modules/build -e modules/verification -e modules/release
python -m unittest discover -s modules/release/tests -p "test_*.py"
```

The shared checkout command remains `python modules/ci/run.py --profile plan`. Root Rust/CAD integration harnesses and frozen fixtures remain in their current paths for this initial structural change.
