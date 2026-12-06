# Build

Build configuration and action resolution, immutable Runtime and Forge preparation, host provisioning and build identity.

From the repository root, install the local dependency closure in a clean Python 3.12 environment and run this owner's tests:

```sh
python -m pip install -e modules/build
python -m unittest discover -s modules/build/tests -p "test_*.py"
```

The shared checkout command remains `python modules/ci/run.py --profile plan`. Frozen product fixtures and the separately locked Rust qualification harness remain under root `tests/`. No additional CI runner is required.

## Ordinary Runtime revision update

After selecting a qualified full Runtime commit, run from a clean Remote checkout:

```sh
python -m buildctl.refresh_runtime --revision <full-sha>
python -m buildctl.refresh_runtime --revision <full-sha> --apply
```

The first command prepares and prints a reviewable diff using a temporary Git worktree. The second explicitly applies the same verified three manifests and two standard Cargo lockfiles. It leaves an existing `.deps/forge-runtime` checkout intact; prepare the new dependency normally after preserving or explicitly removing the old checkout. It never commits or creates a release. Unrelated lock graph changes require separate review.
