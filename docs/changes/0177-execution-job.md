# Headless execution job (#177)

Refs #165/#157. Separate internal CAD execution scheduling, one bounded terminal reply and live diagnostic snapshot from the editor. Job accepts the existing Backend and a wake callback, owns no Workspace, parameters, GUI or provider. Execution remains the semantic state machine and sole CAD binding authority. ParameterState accepts only replies approved by Execution. The thin execution_ui adapter chooses NativeBackend, polls without waiting and commits on the owner thread. Preserve final authoritative trace, intermediate best-effort bounded trace, pending guard and unknown/lost-worker handling. Handle thread creation error with the existing worker_lost path instead of panicking. No new executable, runtime pin, lock, geometry API, publication or grant change.

Independent tests: delayed fake backend, live trace while owner remains responsive, exact final reply/wake, backend error as ordinary reply, worker disconnect as unknown state. Existing real consumer (Linux native/desktop and Windows native) qualification required, then restore fast. No claim of production general WASM execution or manual Windows/provider acceptance.

## Qualification

Exact head `786db0ca428f679549ab077a4518a88b1e95470c`: [consumer 47314162330](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47314162330) passed Linux and Windows, including actual native CAD and applicable desktop gates. Linux: 124 core + 6 stub + 130 runtime + 5 desktop tests, including all three new execution-job tests. Job wall times: verify (ubuntu-latest): 247s; qualify (windows-latest): 422s. Reconcile only the unrelated accepted #176 cache/controller change and restore fast; no change to the qualified Rust implementation.
