# Headless command availability (#161)

Independent modularity slice for #157. Extract existing pure enablement, local Run-confirmation exception and remote workspace/local-only checks into `commands::Availability` in the headless core. Editor supplies current owner state; schema validation, dispatch order and actual authorization remain unchanged. No new API command, grant, behavior, runtime, file operation or dependencies.

Test independently: dirty parameter draft allows the local Run confirmation UI but denies direct execution; pending confirmation disables local actions; busy/close/disconnected/unrunnable deny Build; remote Configure/Save remain local-only, Open/SaveAs require the existing workspace grant, screenshots remain independently guarded. Keep existing GUI, control and Assistant acceptance. Qualify actual Linux mcp-ui and restore fast; Windows full product acceptance separate.

Qualification: Linux `mcp-ui` [47298165245](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47298165245) passed on head `48cd37045daef9fed8e21fb6a83c6bced3d1f76e`: 109 headless and 113 feature-enabled core tests, 6 explicit protocol tests, 9 desktop tests and existing GUI acceptance. Eight existing separately gated tests ignored in each core configuration. Windows full product acceptance not claimed. Restore `fast` after qualification.
