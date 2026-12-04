# Headless command availability (#161)

Independent modularity slice for #157. Extract existing pure enablement, local Run-confirmation exception and remote workspace/local-only checks into `commands::Availability` in the headless core. Editor supplies current owner state; schema validation, dispatch order and actual authorization remain unchanged. No new API command, grant, behavior, runtime, file operation or dependencies.

Test independently: dirty parameter draft allows the local Run confirmation UI but denies direct execution; pending confirmation disables local actions; busy/close/disconnected/unrunnable deny Build; remote Configure/Save remain local-only, Open/SaveAs require the existing workspace grant, screenshots remain independently guarded. Keep existing GUI, control and Assistant acceptance. Qualify actual Linux mcp-ui and restore fast; Windows full product acceptance separate.
