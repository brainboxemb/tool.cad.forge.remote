# Windows portable preview — acceptance record

This is a recording template for the maintainer's first test, not a claim that Windows GUI acceptance has passed. Use the exact artifact of a green Linux + Windows preview run. Do not replace a failed test with a different binary.

## Identity

| Field | Observation |
| --- | --- |
| CI run and artifact link | |
| Remote commit (manifest.json) | |
| Shared runtime revision | |
| Executable SHA-256 (matches manifest) | |
| Windows version / architecture | |
| SolidCraft and CLI versions | |
| Date and tester | |

## Manual acceptance

Prepare a temporary folder, save existing work in SolidCraft, and use only trusted source. Follow the packaged user_manual.md. No Rust, Python or Forge plugin is required.

| ID | Action | Expected observation | Result / notes |
| --- | --- | --- | --- |
| W01 | Extract the ZIP and verify the hash | Executable, both manuals, manifest, native evidence, examples and license notices present | |
| W02 | Start Remote with no control token | Native editor opens; no installer or system Python required; Remote Control disabled | |
| W03 | Open examples/box.py and edit/save a copy | Local file round trip; no automatic CAD build | |
| W04 | Start SolidCraft 0.54.1 with control and connect | Correct desktop connected; Run available | |
| W05 | Run box.py | New design tab, one closed 20×10×5 mm box (1000 mm³); previous design preserved | |
| W06 | Run parameter_box.py | Parametric body; change width_mm to 80 and rebuild, or change native parameter in the generated design | |
| W07 | Run parameter_plate.py | Plate with sketch-based feature, visually valid | |
| W08 | Run component_context.py | Component structure and multiple bodies | |
| W09 | Run invalid_box.py | INVALID_DIMENSION; no new tab or change to selected design | |
| W10 | Run syntax_error.py | MODEL_SYNTAX_ERROR and line location; no new tab or change | |
| W11 | Toggle light/dark; resize editor | UI remains usable; source and output readable | |
| W12 | Stop SolidCraft and attempt connection | Clear connection failure; no headless fallback | |
| W13 | Close Remote and reopen the saved source | Source file preserved; no automatic execution | |

Each row: pass, fail or not run. Report failed steps with Run output, model source, manifest identity and optional screenshots. Do not include authentication tokens. A failed manual row is a defect to analyze, not a reason to weaken the Linux or native geometry gates.

## Scope

Earlier native-only Windows CI establishes native geometry, not general Windows window behavior. For integrated previews, check the exact manifest and automated editor evidence; manual usability is still separate. Live update of an existing SolidCraft tab, production installer, automatic updates, plugin mode and richer editing features are deferred. Record usability wishes separately from defects in the accepted preview behavior.

## Follow-up usability checks

Verify default port 27878, selectable Run output and Copy output, Communication and Copy communication (no credentials), visible Connected state after opening a different source and successful Native Run, and a user parameter snapshot after a parameterized model. Verify failure output after attempting an unavailable port; reconnect only when necessary. Confirm no automatic execution on source open.

Test normal SolidCraft Preferences control enablement and token-file discovery, CLI selection through Browse, and a deliberately unavailable port. Never copy or include token contents in the report.

## Source workspace acceptance (#5)

- Open several .py files at once; each appears in its own tab. New creates an empty source tab. Edit two tabs independently and switch between them. Open another file while one is dirty; the unsaved text must survive.
- Save a named file and Save As for an untitled file, including the keyboard shortcuts. Attempt closing a dirty tab and the window; unsaved source must not disappear. Save before closing.
- Copy text from Notepad and paste into the active editor using Ctrl+V; copy selected editor text back to Notepad. Run only the active tab, without reconnecting solely because a source tab changed.
- Confirm version in native title, manifest.json and --version agree; the title build revision must match the prefix of manifest remote_commit.

## Layout acceptance (#6)

- One native application title; interior begins with File/Edit/View/Tools/Help, not a second application heading.
- In light and dark themes check text contrast, selected tabs, enabled/disabled Run and connection state.
- Drag the visible diagnostics grip up and down. Collapse and Expand must preserve the preferred expanded height and leave the status bar visible. Check at minimum window size, then maximize and resize again.
- Check that menu Copy/Paste operate on the source editor and do not execute a model. Run output and Communication retain their own copy actions.

## Historical Step0062 preview acceptance (#64)

- Test Comment/Uncomment on a selected group and undo/redo.
- Toggle a top-level region, save/reopen, restore original source, explicitly Run both states. No automatic build.
- Try the Vent Plate and Bolted Flange examples, including parameter editing; existing CAD tabs must remain intact.
- Verify closing through the window cross, including dirty-source prompt.
- Incoming MCP is not part of this default portable preview. Windows GUI remains manual.

## Historical Step0063 preview acceptance

- Verify the manifest contains all 21 cases, including component_enum_fillet, component_enum_chamfer and component_enum_sharp.
- Run each Enum variant from the example. Compare one closed body and the appropriate corner modification. Verify Named/Dimensions/Key filtering, confirmed expression/value metadata and request-ID correlation in Communication.
- Same-document editing, replacement destination and Windows Assistant are still outside this preview. Do not mark those accepted.

## Assistant and validation preview (current variant)

Apply these rows to manifest status experimental-assistant-preview or experimental-integrated-preview. Record the actual binary and worker SHA-256, exact Forge/runtime/guest identity and agent adapter/version. This extends the manual template; no row has been marked passed here.

| ID | Action | Expected observation | Result / notes |
| --- | --- | --- | --- |
| A01 | Extract the complete package, verify both executable hashes | Matching validation-worker.json and validation-acceptance.json; no system Python needed | |
| A02 | Open a trusted source, introduce invalid Python syntax | Problems reports current revision and source location; no CAD tab created | |
| A03 | Correct syntax but use a nonexistent Forge API, then Validate model | Syntax-valid does not imply model-valid; model diagnostic; no CAD | |
| A04 | Correct model and validate again | Model valid on exact revision; no automatic Run | |
| A05 | Open Assistant beside an active document, resize both columns | Document, Problems and Assistant reachable without overlapping internal windows | |
| A06 | Undock, move to another monitor, resize, then Dock | Same model and conversation; no duplicated state | |
| A07 | Connect the installed provider, send a prompt with model authoring | Real provider can discover installed Forge API, edit scoped in-memory source and validate it; no implicit Run or disk write | |
| A08 | Switch to a private/ungranted document; disconnect Assistant | Scope does not widen; disconnect revokes model access | |
| A09 | Close Assistant OS window with dirty document | Main window and dirty source remain; grant revoked | |
| A10 | Start a separate disposable copy without the matching validator | Reports unavailable; no native fallback or misleading success | |

Do not infer real Windows/provider usability from Linux GUI, headless validation or Windows subprocess tests. Treat A10 as a negative check in a disposable copy only. Preserve original package bytes for the remaining rows.

## Integrated Windows project preview (#247)

Apply these rows only to manifest status `experimental-integrated-preview`, platform Windows. The automated gates and the maintainer's manual acceptance are separate. A qualified package includes real local WASM editor and project publication evidence, not a general grant for arbitrary CAD operations or an acceptance of the actual installed Assistant provider.

Record the CI run/artifact, `manifest.json` binary and validation-worker hashes, `wasm_execution.identity` (Runtime and Forge revisions, ABI and guest SHA-256), SolidCraft version and tester. Check every entry in `SHA256SUMS` before using the package. Keep the original extracted files and perform the following source edits in a disposable copy of the bundled project.

### Verify the extracted package

Use a fresh extraction directory. The downloaded ZIP SHA-256 must match the GitHub Actions artifact digest (when available); the following PowerShell check is for the files inside the extracted ZIP. Open PowerShell in the directory containing manifest.json and SHA256SUMS:

```powershell
$manifest = Get-Content -LiteralPath .\manifest.json -Raw | ConvertFrom-Json
if ($manifest.status -ne 'experimental-integrated-preview' -or
    $manifest.platform -ne 'Windows') {
    throw 'Wrong preview or platform'
}
$checks = @(Get-Content -LiteralPath .\SHA256SUMS)
if ($checks.Count -eq 0) { throw 'Empty checksum list' }
foreach ($line in $checks) {
    if ($line -notmatch '^([0-9a-f]{64})  (.+)

| ID | Action | Expected observation | Result / notes |
| --- | --- | --- | --- |
| I01 | Verify package contents and identity | Both executables, both manuals, manifest, native/Assistant/validation evidence, wasm-cad-verification.json, wasm-publication-results.json, wasm-editor-results.json, wasm-editor.png and SHA256SUMS; exact binary and guest identity match | Not run |
| I02 | Open File > Open Project and select examples/projects/simple_box/cbpf/proj.yml in the copy | model.py opens, Explorer shows Helper.py and proj.yml; Project Settings shows entry model.py and import path .; no automatic CAD run | Not run |
| I03 | Open Problems and choose Validate project | Valid project; no CAD tab or geometry change | Not run |
| I04 | Select WASM (experimental) locally, Connect and Run the entry | Separate CAD design tab containing a 1 × 2 × 3 mm closed box (6 mm³); original CAD design preserved | Not run |
| I05 | Open Helper.py, change Box(1,2,3) to Box(2,2,3) without saving; return to model.py and Validate project | Valid project uses the unsaved helper overlay; no CAD change on validation; Helper.py remains dirty | Not run |
| I06 | Run model.py again using the unsaved helper | Separate design tab, 2 × 2 × 3 mm box (12 mm³); original files unchanged; Run history identifies the entry revision and retains measurements | Not run |
| I07 | In the entry editor, replace Helper with MissingHelper without saving; Run | Missing-import diagnostic; no new CAD tab, no native fallback, existing geometry preserved | Not run |
| I08 | Restore the entry and helper buffers, reconnect if required, then Run | Original 6 mm³ geometry can be generated again; no hidden disk writes | Not run |
| I09 | Request Run from the Assistant without using the local Run action | No remote/Assistant Run grant, no CAD publication; source editing/validation remain distinct permissions | Not run |
| I10 | Repeat with Explorer and Assistant visible, resize and change monitor | Usable layout, consistent document and dirty-state ownership; actual provider acceptance recorded separately | Not run |

### Catalog-shaped workspace (additional manual acceptance)

Create a disposable folder with this layout, using the same two-line entry and Box helper from the bundled simple_box project. Use Helper.py in a and b with widths 1 and 2 respectively (other dimensions 2 and 3). Open the **workspace** folder first, not only the assembly folder, so the two sibling component directories are within the authorized local root.

```text
workspace/
  models/
    assembly/cbpf/model.py
    assembly/cbpf/proj.yml
    a/cbpf/Helper.py
    b/cbpf/Helper.py
```

Set assembly/cbpf/proj.yml to:

```yaml
schema: 1
entry: model.py
import_paths:
  - ../../a/cbpf
  - ../../b/cbpf
```

| ID | Action | Expected observation | Result / notes |
| --- | --- | --- | --- |
| I11 | Validate project and Run the assembly entry with the two ordered paths | First matching Helper module wins; 6 mm³. Neither helper is edited. Validation itself creates no CAD | Not run |
| I12 | Reverse the two paths in Project Settings, Save, validate and Run | 12 mm³. Reopen proj.yml and verify the saved order; no global configuration change | Not run |
| I13 | Change paths to the single wildcard `../../**/cbpf`, Save, validate and Run | Deterministic sorted directory expansion; a precedes b, giving 6 mm³. Only the reachable Helper module is collected | Not run |
| I14 | Set path `../../../../outside` and attempt project validation/Run | Escape is rejected, no CAD publication and no access outside the selected workspace. Restore the original valid descriptor and revalidate | Not run |

These are manual tests of the catalog-style configuration and path ordering, not a claim that the full catalog or unsupported modeling operations work through WASM. The upstream Runtime unit test `exact_order_closure_and_buffers` exercises the wildcard and shadowing contract; the integrated binary fixture exercises a simpler actual two-file project.

Only the reviewed experimental WASM operations are in scope. Use the existing native rows W01–W13 in Native mode and A01–A10 for Assistant/validator acceptance. Do not mix binaries, infer general CBPF modeling support from these fixtures, or mark manual rows passed from CI logs.
) {
        throw 'Invalid checksum entry'
    }
    $expected = $Matches[1]
    $file = $Matches[2]
    $actual = (Get-FileHash -LiteralPath $file -Algorithm SHA256 -ErrorAction Stop).Hash
    if ($actual -ne $expected) { throw "Checksum mismatch: $file" }
}
$manifest.build_identity
$manifest.wasm_execution.identity
"Verified $($checks.Count) listed files"
```

This checks integrity of the listed files, not publisher authenticity or the completeness of an arbitrary ZIP. The release handoff must also identify the exact qualified artifact, full inventory and both executable identities. Do not mix extracted files from different builds. The portable app needs the matching sibling validation worker; use the documented SolidCraft version and Visual C++ x64 Redistributable if Windows reports a missing runtime DLL. No system Python or Rust installation is needed for the portable preview.


| ID | Action | Expected observation | Result / notes |
| --- | --- | --- | --- |
| I01 | Verify package contents and identity | Both executables, both manuals, manifest, native/Assistant/validation evidence, wasm-cad-verification.json, wasm-publication-results.json, wasm-editor-results.json, wasm-editor.png and SHA256SUMS; exact binary and guest identity match | Not run |
| I02 | Open File > Open Project and select examples/projects/simple_box/cbpf/proj.yml in the copy | model.py opens, Explorer shows Helper.py and proj.yml; Project Settings shows entry model.py and import path .; no automatic CAD run | Not run |
| I03 | Open Problems and choose Validate project | Valid project; no CAD tab or geometry change | Not run |
| I04 | Select WASM (experimental) locally, Connect and Run the entry | Separate CAD design tab containing a 1 × 2 × 3 mm closed box (6 mm³); original CAD design preserved | Not run |
| I05 | Open Helper.py, change Box(1,2,3) to Box(2,2,3) without saving; return to model.py and Validate project | Valid project uses the unsaved helper overlay; no CAD change on validation; Helper.py remains dirty | Not run |
| I06 | Run model.py again using the unsaved helper | Separate design tab, 2 × 2 × 3 mm box (12 mm³); original files unchanged; Run history identifies the entry revision and retains measurements | Not run |
| I07 | In the entry editor, replace Helper with MissingHelper without saving; Run | Missing-import diagnostic; no new CAD tab, no native fallback, existing geometry preserved | Not run |
| I08 | Restore the entry and helper buffers, reconnect if required, then Run | Original 6 mm³ geometry can be generated again; no hidden disk writes | Not run |
| I09 | Request Run from the Assistant without using the local Run action | No remote/Assistant Run grant, no CAD publication; source editing/validation remain distinct permissions | Not run |
| I10 | Repeat with Explorer and Assistant visible, resize and change monitor | Usable layout, consistent document and dirty-state ownership; actual provider acceptance recorded separately | Not run |

### Catalog-shaped workspace (additional manual acceptance)

Create a disposable folder with this layout, using the same two-line entry and Box helper from the bundled simple_box project. Use Helper.py in a and b with widths 1 and 2 respectively (other dimensions 2 and 3). Open the **workspace** folder first, not only the assembly folder, so the two sibling component directories are within the authorized local root.

```text
workspace/
  models/
    assembly/cbpf/model.py
    assembly/cbpf/proj.yml
    a/cbpf/Helper.py
    b/cbpf/Helper.py
```

Set assembly/cbpf/proj.yml to:

```yaml
schema: 1
entry: model.py
import_paths:
  - ../../a/cbpf
  - ../../b/cbpf
```

| ID | Action | Expected observation | Result / notes |
| --- | --- | --- | --- |
| I11 | Validate project and Run the assembly entry with the two ordered paths | First matching Helper module wins; 6 mm³. Neither helper is edited. Validation itself creates no CAD | Not run |
| I12 | Reverse the two paths in Project Settings, Save, validate and Run | 12 mm³. Reopen proj.yml and verify the saved order; no global configuration change | Not run |
| I13 | Change paths to the single wildcard `../../**/cbpf`, Save, validate and Run | Deterministic sorted directory expansion; a precedes b, giving 6 mm³. Only the reachable Helper module is collected | Not run |
| I14 | Set path `../../../../outside` and attempt project validation/Run | Escape is rejected, no CAD publication and no access outside the selected workspace. Restore the original valid descriptor and revalidate | Not run |

These are manual tests of the catalog-style configuration and path ordering, not a claim that the full catalog or unsupported modeling operations work through WASM. The upstream Runtime unit test `exact_order_closure_and_buffers` exercises the wildcard and shadowing contract; the integrated binary fixture exercises a simpler actual two-file project.

Only the reviewed experimental WASM operations are in scope. Use the existing native rows W01–W13 in Native mode and A01–A10 for Assistant/validator acceptance. Do not mix binaries, infer general CBPF modeling support from these fixtures, or mark manual rows passed from CI logs.
