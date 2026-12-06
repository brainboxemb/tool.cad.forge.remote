# Verification

Native CAD, WASM, GUI, MCP, Assistant and paired validation qualification; `remote_qualification` owns the maintained Python product test drivers.

From the repository root, install the local dependency closure in a clean Python 3.12 environment and run this owner's tests:

```sh
python -m pip install -e modules/build -e modules/verification
python -m unittest discover -s modules/verification/tests -p "test_*.py"
```

The shared checkout command remains `python modules/ci/run.py --profile plan`. Frozen product fixtures and the separately locked Rust qualification harness remain under root `tests/`. No additional CI runner is required.
