# Version-bound Forge DEV authoring API (#132)

Supersedes the draft 14-example-only prototype. The maintainer's actual
Windows Codex session created a model but guessed forge.box, plate.cut,
translate and result. Use the existing qualified upstream generated
modeling.json, not a second API inventory or old SCPF content. Exact
Step0063 artifact at build/dev immutable 0e6dbaaf12150706650bcea272887331b4a07611, Git blob
a79ebdc04b72d9d566242721d03c6c39b305574c, qualification manifest blob 1a53054a8489303bdd7137b7df91bc13bbbf3c3c,
source cd047683336d2860706256b99c048f342fed2e74, passed all gates. 96 operations, eight geometry
types, existing exact examples and operator/signature metadata. Embed the
unchanged generated artifact with a provenance record and verify its
Git blob and runtime identity at build time. No runtime network.
Remove the prototype example-only registry rather than maintain two copies.
Expose api_index(category=index or a listed category) and api_lookup(name=
stable ID, exact name or owner-qualified symbol). Bounded output, no expected
IR/traces by default, ambiguity explicit, reject unknown names and path
queries, suppress on mismatch. Use session context to require grounded
lookup before model authoring. Test exact Box/Hole/pattern/cut and ambiguous
move through actual ACP fixture; no execution permission or full skill
claim. Real Codex repeat acceptance after combined Windows preview. The
full Forge-owned skill proposal #339/#340 and S77 runtime update #54/#56
remain independent; update this artifact with the accepted runtime pin.

2026-12-03: combined run 47199552586 Linux passed; Windows failed at the exact artifact hash/identity gate before compilation. Windows Git text checkout conversion is the leading explanation (no attributes existed). Mark the exact generated modeling.json as -text so checkout cannot rewrite line endings; preserve strict byte hash, do not normalize input in the verifier. Add a regression exercising Git autocrlf=true and rejection of altered bytes; retry combined qualification.
