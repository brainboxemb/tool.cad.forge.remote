# Edit generated parameters (#26)

First bounded slice: typed, UI-independent draft and validation, no live mutating command.

## Design

SolidCraft 0.53.0 exposes parameters.list with source, expression, unit, display_value, uses, used_by, read_only and error. The batch parameters.change {changes:{name:value}} updates existing expressions together and rebuilds once. It may return feature errors even when the RPC succeeds. A successful response alone is not geometric acceptance.

Bind the pending draft to both stable Remote source tab/revision and the exact generated document ID/revision. Never silently replace derived formulas. For the initial slice, permit finite numeric changes only for independent literal user parameters in their existing display unit. Unknown/malformed, text, converted expressions, feature inputs and driven values are read-only. Keep current expressions and evaluated values visible. No Python source rewrite or saved defaults yet.

SolidCraft v0.53.0's engine.execute does not expose a documented atomic design ID/revision condition. A check followed by a live mutation can race with a tab switch. document.import is explicitly destructive to the active tab and is not acceptable. Initial Apply should instead stage a private copy of the exact last generated design (capture a bounded immutable snapshot at successful generation, do not trust a subsequently modified path), verify source and native document bindings, reopen in a separate headless session, re-read editable parameter metadata, apply the batch, reject reported feature errors, validate measurement/body integrity and save to a new file without overwrite. Publish only as a new tab using the existing verified publication path. Preserve the original CAD design, never auto-retry a lost publication reply. The UI must label this Apply to new CAD tab; native in-place editing requires an atomic guarded host command or a separately qualified transaction contract. A new Run uses Python defaults, not implicit persisted overrides. A later source update feature needs reliable Forge source provenance.

## Qualification

- Fast: malformed/duplicate rows, finite values, read-only/dependent rows, stale source and native revision, revert, exact batch argument generation.
- Native: independent reopen and real Step0052 consumer plate thickness and spacing changes, four hole centers and volume; invalid dimensions/units and failed feature rebuild produce no published copy.
- GUI: edit multiple fields, revert, Apply to new CAD tab, no source changes, stale tab/revision refusal, repeated edit lifecycle and retained old tab; Windows manual test.
- Do not expose write RPC or enable an Apply button before the staging and publication gates are implemented and qualified.

This PR implements only the draft foundation. No new dependency, no runtime pin change, no additional permissions.

## Second slice: native staging

The worker now accepts a private parameter_edit operation using only source.sc and edited.sc within its existing workspace, revalidates the draft against the reopened table, applies one named numeric batch, refuses feature errors/invalid closed solids/changed body counts, saves without overwrite and independently reopens the edited result. It never uses the desktop connection or modifies the input design. Actual native gate exercises the parameter box, preservation of derived expressions, invalid geometry and read-only input refusal, and compares independent volume. The UI publication path and immutable snapshot capture are still pending. Initial scope intentionally excludes edits that change body count, nonliteral expressions, unit conversion and text. This is not a sandbox.

## Third slice: local UI and publication

Capture immutable native bytes before publication, retain in private execution state only when the exact new CAD tab and parameter snapshot are verified. Work::EditParameters uses the existing bounded worker and isolated stage. Revalidate source and design binding, keep the old CAD tab, and verify edited parameters after new-tab publication. Numeric local controls and explicit Apply/Revert, no new remotely mutating command. Pending drafts block source/context changes and close requires explicit discard. Actual GUI test measures both original and edited tabs independently. Qualification remains required.
