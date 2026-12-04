# User manual — Forge CAD Remote Native preview

## 1. Wat is deze preview?

Dit is een portable ontwikkelversie voor de eerste handmatige acceptatie. Geen installer, geen systeemwijzigingen door een installer en geen aparte Python- of Forge-plugin-installatie nodig. De ZIP bevat de editor, ingebouwde Forge-runtime, voorbeelden, CHANGELOG.md en kwalificatiebewijs. SolidCraft 0.54.1 en de bijbehorende CLI zijn afzonderlijke vereisten. De Windows GUI moet nog handmatig worden geaccepteerd; een groen headless rapport is geen Windows GUI-test.

Gebruik uitsluitend vertrouwde lokale Python-modellen: de Native runtime is geen sandbox. Werk bij de eerste test met een nieuw, niet-kritisch SolidCraft-document en bewaar belangrijk werk eerst.

## 2. Download en uitpakken

Open de geslaagde preview-run van de [Remote CI](https://github.com/brainboxemb/tool.cad.forge.remote/actions) en download `forge-cad-remote-preview-Windows-X64` onder Artifacts (GitHub-aanmelding kan vereist zijn). Gebruik alleen een run waarin de Linux full-gate én Windows platform-gate geslaagd zijn. Pak de hele ZIP uit in een eigen map. Controleer in `manifest.json` de platformwaarde Windows, SolidCraft-versie en exacte revisies. Bij twijfel controleer je de SHA-256 in PowerShell vanuit de uitgepakte map:

```powershell
Get-FileHash .\forge-cad-remote.exe -Algorithm SHA256
```

De hash moet gelijk zijn aan `binary_sha256` in het manifest. Er is geen publieke stabiele release; gebruik geen willekeurig CI-bewijsartifact als executable.

## 3. Starten

1. Zorg dat SolidCraft 0.54.1 en de bijbehorende `solidcraft-cli.exe` beschikbaar zijn. Gebruik de volledige paden naar jouw installatie of uitgepakte SolidCraft-versie.
2. Zet in SolidCraft **Preferences → Assistant → Agents through MCP → Let AI agents connect** aan. Controleer de daadwerkelijk luisterende poort; 27878 is de standaard, maar een bezette standaardpoort kan naar een volgende vrije poort leiden. Alternatief: start SolidCraft expliciet met control ingeschakeld:

```powershell
& 'C:\pad\naar\solidcraft.exe' --control 27878
```

3. Start de uitgepakte `forge-cad-remote.exe` met een dubbelklik; er hoort geen apart opdrachtpromptvenster te verschijnen. Selecteer **Native**, selecteer via **Browse…** het volledige pad naar `solidcraft-cli.exe` en bij Port `27878` (of de daadwerkelijk gebruikte poort).
4. Open `examples/box.py`. Klik **Connect**, wacht op een geslaagde verbinding en klik **Run**. De editor voert bij Open geen code uit.
5. SolidCraft opent een nieuw tabblad met een box van 20 × 10 × 5 mm (1000 mm³). Het vooraf geopende ontwerp blijft ongewijzigd. Na een geslaagde Native Run blijft de verbinding beschikbaar wanneer het nieuwe tabblad is geverifieerd. Openen van een ander Python-bestand verbreekt de verbinding niet. Bij een gewijzigd SolidCraft-document of onzekere fout: Reconnect.

Linux: maak na uitpakken het bestand uitvoerbaar indien nodig (`chmod +x forge-cad-remote`), start de overeenkomstige SolidCraft-host en gebruik de Linux CLI.

## 4. Eerste acceptatietest

| Test | Verwachting |
| --- | --- |
| box.py | Eén box, 1000 mm³; nieuw tabblad |
| parameter_box.py | Parametrische box; wijzig width_mm van 60 naar 80 en bouw opnieuw |
| parameter_plate.py | Plaat met uitgesneden profiel |
| component_context.py | Meerdere geometrische bodies in de componentcontext |
| invalid_box.py | Ongeldige dimensie wordt gemeld; bestaand ontwerp blijft intact |
| syntax_error.py | Python-syntaxfout met bronlocatie; geen nieuw ontwerp |
| Open en Save As | Python-bron opent zonder uitvoering; wijzigingen kunnen lokaal worden opgeslagen |
| Thema | Licht/donker werkt; controleer leesbaarheid |

Gebruik New voor een leeg document en Open voor een extra tabblad. Save bewaart het actieve bestand; bij een nieuw bestand volgt Save As. Een ster markeert wijzigingen. Sla gewijzigde tabbladen op voordat je ze sluit. Run voert alleen de actieve bron uit. De titelbalk toont de Cargo-versie en buildrevisie. Gebruik verschillende bestandsnamen voor experimenten. Een geslaagde build opent telkens een nieuw tabblad; een bestaand tabblad live bijwerken is nog niet ondersteund.

## 5. Problemen en feedback

- Connect mislukt: controleer Native-modus, CLI-pad, SolidCraft-versie, de actieve desktop en control-poort. De CLI leest standaard de SolidCraft-control-token uit het tokenbestand van die poort. Start Remote onder dezelfde Windows-gebruiker. Als je bewust `SOLIDCRAFT_CONTROL_TOKEN` gebruikt, moet diezelfde waarde in de omgeving van Remote beschikbaar zijn; deel deze nooit in een issue. Verbind opnieuw nadat je de oorzaak hebt hersteld.
- Run niet actief: controleer de verbinding en of de editor niet leeg is. Na een geslaagde Native Run is opnieuw verbinden niet nodig als Connected zichtbaar blijft.
- Run mislukt: selecteer de tekst of gebruik Copy output in Run output; kijk of het bestaande SolidCraft-ontwerp behouden is. Geen automatische retry.
- Startprobleem: zie developer_manual.md voor een start met omgeleide uitvoer. Deel de melding in plaats van beveiligingsinstellingen uit te schakelen.

Vermeld bij een issue het manifest (zonder geheime gegevens), Windows-versie, model of minimale reproductie, stappen, Run output en eventueel een screenshot.

## 6. Grenzen van de preview

Eenvoudige editor, geen definitieve installer, syntax highlighting of autocomplete; geen live update van een eerder gegenereerd tabblad. Tijdelijke staging-bestanden blijven bewaard. Gebruik een lokale Windows-schijf voor de tijdelijke map; de adapter zet bestaande korte DOS-padnamen om naar volledige paden zonder SolidCraft-toegangscontrole te versoepelen. Plugin mode, WASM en macOS vallen buiten de eerste Windows-preview. Remote Control is standaard uitgeschakeld; voor geavanceerde lokale automatisering zie developer_manual.md. Een Python-installatie is alleen nodig als je zelf ontwikkeltools wilt gebruiken.

## 7. Diagnose en parameters

Communication toont per afgeronde Connect of Run de MCP-methodes, status en duur, inclusief de geïsoleerde geometriesessie. Gebruik Copy communication. Dit is een begrensde trace zonder request-/response-payloads of credentials. Bij een mislukte CLI-start of MCP-aanroep verschijnt indien beschikbaar begrensde, geredigeerde stderr in Run output. Parameters toont na een succesvolle Run de door SolidCraft gerapporteerde gebruikersparameters (naam, expressie, waarde en eenheid) van het zojuist gegenereerde ontwerp. Je kunt onafhankelijke numerieke invoerparameters in een nieuwe CAD-tab toepassen; zie Parameters bewerken hieronder. Afgeleide parameters blijven alleen-lezen. Bij bronwijziging of openen wordt de momentopname gewist. De standaardpoort is 27878; stel bij een afwijkende SolidCraft-controlpoort dezelfde waarde in beide programma's in.

Bij een verbindingsprobleem op Windows kun je in PowerShell `Test-NetConnection 127.0.0.1 -Port 27878` uitvoeren (pas de poort zo nodig aan). `TcpTestSucceeded: True` bewijst alleen dat er iets luistert; Connect controleert ook het MCP-protocol en authenticatie. Deel nooit de inhoud van een tokenbestand. Connected betekent de laatst geverifieerde verbinding, geen permanent open socket; elke Run controleert de actieve ontwerpidentiteit opnieuw.

Open ondersteunt meerdere geselecteerde Python-bestanden. Sneltoetsen: Ctrl+N, Ctrl+O, Ctrl+S en Ctrl+Shift+S. De versie staat ook in manifest.json; de buildrevisie onderscheidt previews met dezelfde packageversie.

Diagnostics is een echt onderpaneel met Run output, Communication en Parameters. Gebruik de zichtbare bovenrand om de hoogte aan te passen of Collapse/Expand om de inhoud tijdelijk te verbergen. De statusbalk blijft zichtbaar. De native titelbalk is de enige applicatietitel; de toolbar is voor werkruimtecommando's.

De menubalk bevat File, Edit, View, Tools en Help. Edit gebruikt het echte systeemclipboard voor de broneditor. De Run-knop is de primaire actie; de verbindings- en versiestatus staan in een aparte statusbalk.

## Afsluiten

Het kruisje of File → Exit sluit een schoon document direct. Bij gewijzigde tabbladen verschijnt een dialoog: Save all and close, Discard and close of Cancel. Bij een lopende CAD-bewerking blijft het venster open totdat deze klaar is; je kunt de afsluitvraag annuleren. Een geannuleerde of mislukte opslag laat de nog niet opgeslagen tabbladen open.

## Versie opzoeken

Open Help → About voor de exacte ontwikkelversie, bouwdatum, Forge DEV-stap, Forge- en runtime-revisies, doelversie van SolidCraft en platform. Kopieer de gegevens via Copy build information. Dezelfde identiteit staat in manifest.json en BUILD_ID.txt van de preview; --version en --version-json geven tekst respectievelijk JSON bij omgeleide uitvoer. De doelversie en de gemeten versie van de verbonden SolidCraft-applicatie zijn afzonderlijke gegevens.

Forge Remote gebruikt eigen lichte en donkere werkplaatsthema's: koele grijsblauwe oppervlakken, een subtiel groenblauw accent en afzonderlijke statuskleuren. De eigen applicatietitel en native Windows-titelbalk blijven behouden. Wissel met Light/Dark in de menubalk.

De About-dialoog toont naast de doelversie ook de laatst geverifieerde versie en commit van de verbonden SolidCraft-applicatie. Bij een verbroken verbinding of een host die geen versie rapporteert staat er Not connected or version unavailable. Copy build information blijft de onveranderlijke identiteit van de eigen Remote-build kopiëren.

## Parameters bewerken

Open Parameters na een geslaagde Run. Bewerk onafhankelijke numerieke invoerparameters in New value (in de bestaande eenheid). Afgeleide waarden en tekst blijven alleen-lezen. Apply to new CAD tab valideert de wijzigingen in een aparte SolidCraft-sessie en opent alleen de geldige kopie. Revert pending wist de nog niet toegepaste invoer. De oorspronkelijke CAD-tab en Python-code blijven intact. Een volgende Run gebruikt de Python-waarden. Zolang er wijzigingen in voorbereiding zijn, moet je Apply of Revert kiezen voordat je de bron of verbinding wijzigt. Bij een extern gewijzigde CAD-tab, onbekende revisie, ongeldige geometrie of mislukte verbinding wordt de bewerking geweigerd. Niet-toegepaste CAD-invoer wordt nooit automatisch opgeslagen. Windows-gebruikersacceptatie nog vereist.

## Experimental incoming MCP (development builds only)

De bestaande portable preview bevat deze functie nog niet. In een ontwikkelbuild met `incoming-mcp` kan via **Tools → MCP Server…** expliciet een lokale, alleen-lezen verbinding worden gestart. Standaard staat de server uit. Kies vóór inschakelen of ook de exacte actieve Python-bronrevisie gedeeld mag worden; zonder toestemming worden alleen beperkte metadata gedeeld. Kopieer de verbindingsconfiguratie via de knop en behandel de tijdelijke Bearer-token als een wachtwoord. Deel die niet in logs of openbare configuratie. Stop trekt toegang in; een bronwijziging of tabwisseling trekt bronrechten in. Een verzoek om de applicatie af te sluiten trekt alle toegang in, ook als je het afsluiten annuleert. De alleen-lezen modus kan geen Python wijzigen. Een afzonderlijke, expliciete eenmalige toestemming maakt een lokaal te beoordelen bronvoorstel mogelijk; de server kan nooit Python of CAD-acties uitvoeren. Alleen loopback wordt ondersteund; geen proxy of netwerkpublicatie. De Linux-ontwikkelbuild is gekwalificeerd voor deze alleen-lezen functie. Windows en de bestaande portable preview zijn niet gewijzigd.

### Optionele MCP-bronvoorstellen (ontwikkelfunctie)
In een ontwikkelbuild met incoming-mcp kun je via Tools → MCP Server één expliciet bronvoorstel toestaan. Schakel bron delen en de eenmalige voorsteloptie in en kopieer bewust de verbindingsgegevens. Een voorstel wijzigt de editor pas als je lokaal Apply without running kiest; Reject trekt de toestemming in zonder wijziging. Toepassen vervangt zo nodig niet-opgeslagen tekst, maar slaat nooit op en voert niets uit. Tabbladen met AI-herkomst tonen Run blocked; die blokkade blijft behouden bij bewerken, opslaan en het opnieuw openen van hetzelfde pad binnen de huidige sessie. De herkomstregistratie blijft niet behouden na herstart of externe kopieën. Open en voer uitsluitend onafhankelijk vertrouwde lokale scripts uit. MCP-uitvoering en een algemene sandbox zijn nog niet beschikbaar. De bestaande portable preview bevat deze functie niet.

## Ontwikkelcheckpoint Step0061

De ontwikkelcode is inmiddels gekwalificeerd met Forge DEV Step0061 en SolidCraft 0.54.1 op Linux en voor native CAD op Windows. Dit is nog geen nieuwe portable preview: de bestaande Step0056-download blijft ongewijzigd. Controleer altijd de concrete buildidentiteit via Help → About.

## Regels tijdelijk uitschakelen

Selecteer de gewenste regels in de Python-editor en klik **Comment** boven de editor. Zonder selectie wordt de huidige regel gebruikt. **Uncomment** verwijdert één commentaarlaag. Bestaande opmerkingen krijgen bij Comment bewust een extra laag, zodat dezelfde selectie met Uncomment exact kan worden hersteld. Lege regels blijven intact. Ctrl+Z en Ctrl+Shift+Z maken de bewerking ongedaan of opnieuw. De knoppen wijzigen alleen de broncode, voeren niets uit en slaan niets automatisch op. Een volledig uitgecommentarieerd Python-blok kan een ontbrekende suite opleveren; voeg zo nodig zelf `pass` toe. Zie de sectie Regions hieronder.

## Ontwikkelcheckpoint Step0062

De ontwikkelcode ondersteunt Forge DEV Step0062 en de parametrische Bolted Flange met SolidCraft 0.54.1. De 18 native cases zijn op Linux en Windows getest. De bestaande portable Step0056-preview blijft ongewijzigd; dit is nog geen nieuwe gebruikersdownload.

## Secties aan- en uitzetten (Regions)

Maak een sectie van volledige Python-statements op het hoogste niveau met `# region Hulpfuncties` en `# endregion`. Boven de editor verschijnt de bijbehorende checkbox onder **Regions**. Schakel deze uit om de sectie tijdelijk niet mee te nemen bij Run. De bron zelf verandert: de beginregel wordt `# region [disabled] Hulpfuncties` en elke regel binnen de sectie krijgt `#| ` vooraan. Schakel weer in om exact de oorspronkelijke regels te herstellen. Ctrl+Z/Ctrl+Shift+Z werken ook voor deze wijziging. Opslaan bewaart de toestand; gewone Python buiten Remote respecteert dezelfde comments. Er wordt nooit automatisch gebouwd of opgeslagen. In deze eerste versie worden geneste/ingesprongen secties en interpolated f-/t-strings niet ondersteund; bij onduidelijke of beschadigde markeringen verschijnt een waarschuwing en worden de sectieknoppen niet aangeboden. Een andere sectie kan nog afhankelijk zijn van uitgeschakelde functies of variabelen; controleer de gewone Python-diagnostiek bij Run.

## MCP Server (optionele ontwikkelbuild)

Via Tools → MCP Server… kun je een lokale MCP-server inschakelen voor een externe AI-client. Het venster toont de verleende toegang, bij bronrechten het exacte tabblad en revisienummer, en maximaal 64 recent door de GUI-owner afgehandelde operaties. Clear wist de lokale activiteitenlijst; Stop and revoke trekt de toegang in. Deze lijst blijft zichtbaar na intrekking maar wordt niet naar schijf geschreven. De activiteitenlijst bevat geen broncode of tokens en is geen netwerkcapture. Een bronvoorstel vereist nog steeds lokale beoordeling; uitvoering door de agent is niet beschikbaar. De standaard Step0062 portable preview bevat dit optionele onderdeel niet.

## Assistant setup (optionele ontwikkelbuild)

Tools → Assistant… opent het rechterpaneel naast het document. Met Refresh installed agents zoekt Remote naar Claude Code, Codex en OpenCode ACP-adapters. Found (unverified) betekent uitsluitend dat een kandidaatbestand is gevonden; versie, login en werking zijn nog niet getest. Er wordt niets gestart, geen toegang verleend en geen modelinformatie gedeeld. Chat en uitvoering zijn nog niet beschikbaar. De standaard portable preview bevat dit onderdeel niet.

## Live Communication (ontwikkelcheckpoint)

Het Communication-paneel toont de ouder-operatie gedurende de uitvoering (verversing circa 50 ms). Het traceoverzicht blijft begrensd en bevat geen JSON-payloads. De native staging-worker levert zijn eigen trace nog na afloop; Python Run output is nog niet live. De pijlen tonen de aanvraagpoging en het resultaat van de aanvraag, geen volledige netwerkcapture.

## Externe agent verbinden (zonder Assistant)

Tools → MCP Server… is de bestaande lokale MCP-server. Tools → Assistant… is de optionele geïntegreerde chatbediening, niet een tweede MCP-server of eigen AI-agent. Je kunt Codex of Claude Code dus rechtstreeks met de MCP-server verbinden zonder Assistant.

1. Schakel MCP Server in met uitsluitend de benodigde rechten.
2. Kies Copy Codex TOML voor een sectie in je lokale Codex config.toml of Copy Claude JSON voor een lokale, niet-gecommitteerde MCP-configuratie van Claude Code. Voeg de entry toe aan de bestaande configuratie; overschrijf andere servers niet.
3. Gebruik Copy token om de tijdelijke token afzonderlijk in de procesomgeving van de lokale client in te stellen als FORGE_REMOTE_MCP_TOKEN. Zet de token niet in een repository, commandoregel, log of gedeelde configuratie. De templates zelf bevatten geen token. Start de client met deze omgeving; wis de clipboard na gebruik.
4. Controleer in de client of forge_remote en de toegestane tools zichtbaar zijn. Stop and revoke stopt de server. Bij een nieuwe grant veranderen poort en token; vernieuw de configuratie en clientomgeving. Alleen een client op dezelfde computer kan verbinden.

Configuratiebronnen: https://developers.openai.com/codex/mcp en https://code.claude.com/docs/en/mcp (HTTP en environment-referenties). De templates worden getest met de echte lokale GUI en bestaande HTTP-clienttests; daadwerkelijke Codex/Claude Code interoperabiliteit moet nog apart worden gekwalificeerd. Geen automatische installatie of uitvoering.

## Parameteroverzicht (#85)

Named en Dimensions tonen de bevestigde tabel van SolidCraft, inclusief aantallen, favorieten (alleen lezen), commentaar en Used by. Filter zoekt ook afhankelijkheden. Alleen numerieke onafhankelijke invoer kan voorlopig worden aangepast; Pending wordt nog niet toegepast op het huidige document. Apply maakt een nieuwe CAD-tab. Value blijft de bevestigde waarde. Formules, favorieten wijzigen en CSV/JSON volgen later.

## Communication timeline (#89)

Het Communication-paneel toont per lokale operatie tijd, verbinding, request-ID, richting, methode, resultaat en duur. TX attempt is een aanvraagpoging; RX result is een verwerkt resultaat; Outcome betekent dat de uitkomst onzeker of fout is. Verlies van oudere regels is zichtbaar. Native stagingregels komen voorlopig achteraf als notities; geen volledige pakketcapture. Copy communication blijft de vertrouwde tekstsamenvatting.

## Assistant agent picker (#91)

Selecteer een gedetecteerde agent (Codex, Claude Code, OpenCode, GitHub Copilot CLI). Refresh zoekt alleen naar lokale adapters. Add agent… maakt een tijdelijk profiel voor een geïnstalleerde agent of aangepast uitvoerbaar bestand met argumenten per regel. API endpoint en Connect zijn in dit setupcheckpoint nog niet beschikbaar. Not installed geeft installatie-instructies; niets wordt automatisch geïnstalleerd of gestart.

### Assistant model authoring (experimental)

In Tools → Assistant, choose your agent and press **Connect** to let that session list, read, create and edit the current ForgeScript model and models it creates. This is separate from sharing a single read-only source revision. Switching the selected model does not change the authorization. Changes are unsaved in-memory source; no files or folders are created as model artifacts. Disconnect revokes access. This option does not grant CAD execution; AI-originated source remains blocked from Run. Run history reads cover retained existing source runs, including parameter values when captured and verified for that exact run. Run measurement includes retained body count, volume, closed state and bounding boxes when verified at publication; unavailable is explicit. Detailed geometry inspection and agent-initiated Run are not available in this milestone. Select an agent and Connect without a working directory; the application executable directory is used as the technical ACP cwd. An explicit absolute directory is optional. No directory is created for the session or model. Agents retain OS permissions; this is not a sandbox.

Connect is the explicit session-start action for model authoring. Read-only and chat-only connections are under Advanced connection. Existing external MCP access must be stopped before starting an authoring session. The agent receives a short ForgeScript context via supported ACP systemPrompt, or with the first user prompt. No automatic model turn or filesystem scan is needed. Provider tool discovery must still be confirmed in real use.

Assistant tool activity is updated in place for each tool within a turn. Sparse progress updates retain the last reported title and status. Transcript and transport bounds still apply.

The Assistant dialog uses right-aligned user bubbles, left-aligned selectable replies, Copy controls, elapsed times, expandable tool activity and a fixed bottom composer. Fenced code is formatted; full Markdown and message queueing are not yet supported. Ctrl+Enter sends while ready. The Assistant can be docked beside the document or moved to its own OS window.

Model access status distinguishes awaiting tool discovery, tools discovered, and tools used. These indicate successful authenticated owner requests on the current grant, not proof of the installed provider's general capabilities. If access is revoked, reconnect instead of silently falling back to chat-only.

The model-authoring Assistant can discover the exact installed Forge DEV modeling contract with api_index(category="index"), then a category, and api_lookup(name="primitives3d.box") or another exact operation ID. The reference is the existing upstream generated modeling.json, including real syntax, argument constraints and examples, not guessed API names. A mismatched installed snapshot withholds the reference. Upstream modeling support is not the application's Run capability. The full Forge-owned modeling skill and automatic source validation are separate follow-up work.

De ForgeScript Editor blijft het hoofdvenster met documenttabs, Problems, Output en Parameters. Tools → Assistant… opent standaard het rechterpaneel. Sleep de scheidingsrand om de breedte te wijzigen. Met **Undock** verhuist dezelfde Assistant-sessie naar een zelfstandig OS-venster; **Dock** brengt die terug. Het document wordt niet vervangen en er wordt geen nieuwe sessie gestart. Sluit je het afzonderlijke Assistant-venster, dan wordt de sessie beëindigd en de toegang ingetrokken, zonder het document te sluiten. Op een platform zonder afzonderlijke viewports blijft de Assistant gedockt. De gekozen modus blijft gedurende de applicatiesessie behouden; opslaan van layout en monitorposities tussen herstarts volgt later. Windows Codex en meerdere monitoren moeten nog handmatig worden geaccepteerd.
