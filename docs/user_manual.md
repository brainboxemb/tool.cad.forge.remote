# Gebruikershandleiding — Forge CAD Remote

Deze handleiding beschrijft de huidige ontwikkelpreview. Er is nog geen stabiele release. Zie de [actuele overdracht in de repository](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/handoff.md) voor de laatst gekwalificeerde artifact; het manifest bij jouw ZIP bepaalt welke mogelijkheden en versies die build werkelijk bevat.

## Downloaden en starten

1. Open de geslaagde [CI-run](https://github.com/brainboxemb/tool.cad.forge.remote/actions) uit de overdracht en kies de complete preview voor jouw platform (Assistant-preview voor de Assistant en validatie) (GitHub-aanmelding kan vereist zijn).
2. Pak de ZIP volledig uit. Nieuwe Assistant- en geïntegreerde previews met `validation.adapter: linked` in manifest.json hebben één Remote-executable met ingebedde validatie; een afzonderlijke validator is niet nodig. Bij oudere previews met `validation_worker` in manifest.json moeten Remote en de bijbehorende worker wel naast elkaar blijven staan. De gewone native preview heeft geen Assistant. Meng geen builds.
3. Controleer manifest.json: platform, exacte revisies, SolidCraft-versie en hashes. De meegeleverde handleidingen, voorbeelden, changelog en licenties horen bij de build.
4. Start Forge CAD Remote. Linux: maak het bestand zo nodig uitvoerbaar. Je hoeft geen Rust, systeem-Python of Forge-plugin te installeren voor een complete portable preview.

Systeemeisen: Windows x64 kan de officiële Microsoft Visual C++ x64 Redistributable nodig hebben (beide S103-executables importeren VCRUNTIME140.dll). Linux x64: de S103 Assistant-app vereist glibc-symbolen tot 2.43; de worker tot 2.34. Gebruik een compatibele host; brede Linux-distributieondersteuning is niet gekwalificeerd.

Gebruik op Windows desgewenst `Get-FileHash .\forge-cad-remote.exe -Algorithm SHA256` en controleer bij de Assistant-preview ook de workerhash tegen de bijbehorende manifestinformatie. De handmatige Windows-acceptatie is nog niet volledig vastgesteld.

## SolidCraft verbinden

Gebruik de SolidCraft-versie uit het manifest van jouw preview en de bijbehorende CLI (0.57.0 voor de S117-kandidaat; 0.54.1 voor S110). Activeer in SolidCraft Preferences → Assistant → Agents through MCP de lokale verbinding en controleer de werkelijke poort. Standaard is 27878. Alternatief: start SolidCraft met `--control 27878`.

In Remote selecteer je Native, kies via Browse het volledige pad naar solidcraft-cli en de actieve poort, en klik Connect. Gebruik dezelfde OS-gebruiker voor tokenbestand-discovery. Werk eerst met een niet-kritisch CAD-document. Bewaar bestaand werk voordat je een model uitvoert.

## Documenten en ForgeScript

New opent een leeg document, Open opent een of meerdere .py-bestanden als tabs. Save bewaart de actieve bron; Save As kiest een bestand voor een nieuw document. Een ster markeert wijzigingen. Bij sluiten van gewijzigde tabs of het hoofdvenster kies je opslaan, verwerpen of annuleren. Open voert nooit automatisch code uit. Tijdens Open en Save blijft het venster reageren, maar conflicterende wijzigingen en Run zijn tijdelijk geblokkeerd. Bestandskeuzedialogen blijven modaal. Bij Save all and close worden nieuwe bestandsnamen eerst gekozen; Cancel tijdens het opslaan annuleert het sluiten, niet de reeds gestarte schrijfactie. Controleer bij een onzekere fout de bestanden voordat je opnieuw opslaat.

Open het meegeleverde examples/box.py, verbind en klik Run. Verwacht een gesloten box van 20 × 10 × 5 mm (1000 mm³) in een nieuw SolidCraft-tabblad, terwijl het vorige ontwerp behouden blijft. Een succesvolle native Run kan de verbinding behouden; reconnect bij een onzekere fout of gewijzigde CAD-identiteit. De editor vervangt een bestaand CAD-tabblad niet live.

**Native Run is uitsluitend bedoeld voor vertrouwde lokale Python-bron.** Het is geen sandbox. AI-origin Run blijft in Native geblokkeerd. In de experimentele WASM-modus kan de gebruiker een enkel Assistant-model bekijken en lokaal Run kiezen; dezelfde beperkte CAD-grant geldt. Assistant-projecten en automatische of externe Assistant Run blijven geblokkeerd. Modelvalidatie is geen toestemming om te bouwen.

### Experimentele WASM-uitvoering (geïntegreerde ontwikkelpreview)

Alleen een expliciet gebouwde `wasm-run-preview`-variant bevat WASM (experimental). Kies deze lokaal, verbind met de bij het exacte previewmanifest passende SolidCraft-desktop en klik Run. Connect bereidt de publieke gedeelde Runtime en de exact bijbehorende WASM-module buiten de GUI-thread voor. De experimentele CAD-toegang blijft beperkt tot Box en Sphere met letterlijke afmetingen, plus de gekwalificeerde parametrische Simple Box met mm-parameters en bottom-anchor; andere opdrachten worden geweigerd. Een geslaagde Run publiceert een apart CAD-tabblad en registreert de bijbehorende bronrevisie, meting en Communication-log. Bij een geweigerde opdracht wordt niets gepubliceerd en vindt geen native fallback plaats. Reconnect na een fout. Parameters kunnen via Refresh from SolidCraft opnieuw worden uitgelezen uit het verbonden CAD-document; deze observatie voert geen Python uit en wijzigt het CAD-model niet. Parameterbewerking en externe/Assistant Run zijn in deze modus niet beschikbaar. De status `experimental-integrated-preview` in manifest.json betekent dat dezelfde executable ook de lokale WASM-editor- en projectacceptatie op het betreffende platform heeft doorlopen. De gewone `experimental-assistant-preview` en `experimental-native-preview` bevatten deze modus niet. De Linux ontwikkelbuild blijft afzonderlijk beschikbaar. Handmatige gebruikerstests zijn nog steeds vereist.

## Problems en validatie

In de Assistant-preview wordt syntax na een wijziging automatisch gecontroleerd. Open Problems via de statusregel. Klik Validate model voor een afzonderlijke controle van Forge-semantiek en IR in de geïsoleerde WASM-validator.

- Syntax valid betekent alleen geldige Python-syntax.
- Model valid betekent dat de Forge-modeldefinitie is gevalideerd; het bewijst geen CAD-geometrie.
- Problems toont foutcode, melding en beschikbare regel/kolom.
- Validation unavailable is geen succes of modelprobleem: controleer de complete, bij elkaar horende previewbestanden.
- Resultaten horen bij de huidige bronrevisie. Een wijziging maakt de vorige uitkomst verouderd.

Geen van beide validatievormen voert CAD uit.

## Assistant

Open Tools → Assistant. Kies een lokaal geïnstalleerde agent (bijvoorbeeld Codex, Claude Code, OpenCode of GitHub Copilot CLI). Refresh zoekt beschikbare adapters; Add agent maakt een tijdelijk profiel. Installeer en configureer de gekozen agent zelf. Connect start een expliciete authoring-sessie met modeltoegang tot de dan geselecteerde en door de sessie gemaakte modellen. Advanced connection biedt ook read-only en chat-only. Een agent houdt zijn normale OS-permissies; dit is geen bestandssandbox.

De Assistant staat standaard naast het document. Sleep de scheidingsrand voor de breedte. Undock verplaatst dezelfde sessie naar een zelfstandig OS-venster op ondersteunde platformen; Dock brengt deze terug. Sluiten van het Assistant-venster beëindigt de sessie en trekt de toegang in, niet het document.

Stel een vraag of beschrijf een model; Ctrl+Enter verstuurt wanneer de sessie gereed is. De Assistant kan de geïnstalleerde Forge API opzoeken en geautoriseerde bron in het geheugen aanpassen. Dit is geen automatische bestandsschrijf- of CAD-Run-toestemming. Bekijk wijzigingen en Problems. Disconnect trekt modeltoegang in. Echte provider- en Windows/multi-monitoracceptatie zijn nog afzonderlijke controles.

## Forge API-reference

Open Help > Forge API reference om in de meegeleverde, versiegebonden Forge-modeling API te zoeken. Zoek op naam, operation-ID, categorie of signature, selecteer een operatie of geometry type en bekijk parameters en voorbeelden. Copy signature kopieert alleen tekst naar het klembord; het voert geen model uit en wijzigt geen broncode. Bij een afwijkende geïnstalleerde Forge-versie wordt de reference niet aangeboden. Een snapshot-only reference betekent dat de build-identiteit onbekend is.

## Runs, Parameters, Output en Communication

Runs toont de bewaarde bronuitvoeringen van het actieve document, met run-ID, bronrevisie, status en duur. Kies een oudere uitvoering om het begrensde log, beschikbare geverifieerde geometrie en parameters van die uitvoering te bekijken. Een oudere bronrevisie wordt gemarkeerd; Pending of Unavailable is geen meting. Bij een eerdere bewaarde uitvoering van hetzelfde model toont Runs het verschil in aantal bodies en, uitsluitend bij gesloten bodies met beschikbare metingen, de som van volumes in mm³. Dit is geen test op geometrische gelijkheid en gebruikt nooit de actuele CAD-tab. De lijst is alleen-lezen en vraagt het huidige SolidCraft-tabblad niet opnieuw op. Er worden maximaal 32 bronuitvoeringen in deze sessie bewaard; losse parameterbewerkingen zijn geen nieuwe bronuitvoering.

Parameters toont de door SolidCraft bevestigde waarden van een succesvolle Run. Named en Dimensions hebben een filter; onafhankelijke numerieke invoer kan worden aangepast. Pending is nog niet toegepast. Apply maakt een nieuw geverifieerd CAD-tabblad; de bevestigde waarde en oorspronkelijke bron blijven leidend. Formules of andere niet-ondersteunde bewerkingen niet forceren.

Run output toont resultaat en diagnostiek; Copy output kopieert de tekst. Communication toont begrensde MCP-metadata zoals tijd, methode, richting, request-ID en uitkomst. Het is geen volledige pakketcapture. Een aanvraagpoging is nog geen succesvolle uitkomst. De experimentele WASM-uitvoering toont daarnaast geordende Runtime-events (call-ID, opdrachtnaam, aantallen bytes en uitkomst; geen argumenten of antwoorden). Open Runtime metrics in de Runs-detailweergave voor de werkelijk gemeten uitvoeringstijd, callbacks, bytes, fuel en eventueel de laatste lineaire geheugengrootte. Dat is geen piek-RSS-meting. Python-uitvoer verschijnt als begrensd log na uitvoering, niet als live stdout. Gebruik Copy communication voor diagnose zonder tokens te delen.

## Probleemoplossing en acceptatie

| Probleem | Controle |
| --- | --- |
| Connect mislukt | CLI-pad, SolidCraft-versie uit het manifest, control-poort, actieve desktop en tokenbestand-discovery; reconnect na herstel |
| Run niet beschikbaar | Vertrouwde lokale bron, juiste verbinding, geen onopgeloste bevestiging of actieve operatie |
| Validatie niet beschikbaar | Gebruik complete matching Assistant-preview, inclusief worker |
| Run mislukt | Problems en Run output; controleer dat bestaand CAD-ontwerp behouden is; geen automatische retry |
| Assistant niet gevonden | Installeer/configureer lokale agent, Refresh; geen automatische installatie |
| Startprobleem | [Developer manual](developer_manual.md) voor versie en loguitvoer |

Rapporteer een minimale reproductie, platform, exacte manifestidentiteit en verwachte/werkelijke uitkomst. Deel nooit tokens of credentials. Zie [Windows-acceptatierecord in de repository](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/acceptance/windows-preview.md) voor handmatige teststappen.

### Navigeren vanuit Problems

Klik bij een diagnose met een geldige bronregel op **Go to line**. De editor selecteert de volledige regel in de actieve bronrevisie en scrolt ernaartoe. Verouderde diagnoses of diagnoses zonder een geldige regel bieden geen navigatie. De kolom wordt getoond zoals gerapporteerd; de selectie gebruikt geen aanname over kolomeenheden. Dit verandert geen broncode en voert geen CAD-model uit.


## CBPF Step0117

De actuele S117-kandidaat gebruikt de Python-package `cbpf`: schrijf bijvoorbeeld `from cbpf import Box`. Bestaande scripts met `from forge import ...` moeten de import aanpassen. De API-referentie volgt de exacte upstream snapshot. Nieuwe drawing- en importpadfuncties zijn niet automatisch als Remote-functionaliteit gekwalificeerd. Raadpleeg de manifestidentiteit van het daadwerkelijke pakket.

## Local Explorer

Use File > Open Folder to select a local folder, then expand directories and double-click a Python file to open it in a normal editor tab. View > Toggle Explorer hides or restores the resizable panel. Refresh rescans the directory; the active document is highlighted when visible. The inventory excludes symlinks, common generated directories and is bounded; a warning indicates a partial inventory. Existing tabs remain open when changing folders. This local view does not grant remote or Assistant file access.

A project descriptor lives at `cbpf/proj.yml` next to `model.py`:

```yaml
schema: 1
entry: model.py
import_paths:
  - ../../../components/**/cbpf
```

File > Open Project loads the specified entry into a normal Python tab and opens its directory in Explorer (an existing enclosing Explorer root is retained). Double-click proj.yml in Explorer or choose View > Project Settings for the active script. File > Create Project creates an adjacent proj.yml for a saved script without replacing an existing descriptor. Project Settings contains the entry script and ordered import paths. Add path allows typed relative paths and wildcard patterns; Browse or Add folder converts a selected directory to a portable relative path. Remove deletes a row and arrows change precedence. Save validates changed settings and refuses an externally changed file. There is no separate YAML editor: proj.yml is the storage format. Saving changed settings rewrites the descriptor in standard YAML format and does not retain comments; unchanged settings are not rewritten. Use an external text editor for manual YAML edits. Paths are relative to the descriptor. The nearest descriptor inside the selected local Explorer folder is associated with a script; without an Explorer root only an adjacent descriptor is considered.

In the Assistant preview, open `examples/projects/simple_box/cbpf/proj.yml` with File > Open Project. Select the entry `model.py`, then open Problems from the status bar and choose **Validate project**. It checks the entry and reachable imports in the shared isolated Runtime, including unsaved edits in open helper tabs. Save or revert edited project settings first. Revalidate after external file changes. Missing imports and unsupported import patterns are reported locally; no CAD is executed. A valid project does not grant Run or Assistant access.

For catalog models with sibling dependencies, first use Open Folder on the containing catalog root, then Open Project. Relative import patterns stay inside that selected root. The current CBPF S117 preprocessor supports static flat-module imports and ordered directory/wildcard paths, not dynamic or relative package imports. For a package with status `experimental-integrated-preview`, select WASM (experimental), Connect and click Run on the project entry. Try changing Helper.py without saving, returning to model.py and running again. The exact limited CAD operations are the same as the WASM description above; no native fallback. The ordinary portable native/Assistant preview supports project editing and validation, not Run of configured imports. A project with no configured import paths can still use the existing source-only native Run.

### Pending parameters and Assistant connection

Pending numerieke parameterwijzigingen zijn nog niet toegepast op CAD. De statusbalk toont het aantal; klik daarop om Parameters te openen, kies Apply to new CAD tab of Revert pending. De Assistant toont bij de Connect-knop de specifieke reden wanneer modeltoegang niet beschikbaar is. Selecteer eerst de gewenste agent en klik daarna Connect selected agent; read-only en chat-only blijven afzonderlijke keuzes. Apply toont de lopende CAD-actie en het resultaat in Output. De bestaande document- en revisiebeveiliging blijft gelden.
