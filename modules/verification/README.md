# Verification

WASM and paired validation qualification.

From the repository root, install the local dependency closure and run this owner's tests:

```sh
python -m pip install -e modules/verification
# Include the existing product qualification harnesses on PYTHONPATH.
# POSIX example; on PowerShell set $env:PYTHONPATH = 'tests' instead.
PYTHONPATH=tests python -m unittest discover -s modules/verification/tests -p "test_*.py"
```

The shared checkout command remains `python modules/ci/run.py --profile plan`. Root Rust/CAD integration harnesses and frozen fixtures remain in their current paths for this initial structural change.
