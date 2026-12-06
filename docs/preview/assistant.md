# Forge CAD Remote — Agent Assistant portable preview

Geen installer. Deze variant bevat zowel native Forge/CAD als de optionele Agent Assistant. Controleer manifest.json: status experimental-assistant-preview, features.assistant_connect=true en de exacte build-ID. Open Help → About voor Copy build information. Gebruik [user_manual.md](user_manual.md) en [developer_manual.md](developer_manual.md) voor CAD, de ontwikkelbuild en licenties. native-headless-evidence.json bevat de geometriegevallen uit manifest.json; assistant-preview-evidence.json bevat de afzonderlijke Assistant-kwalificatie. Windows GUI-acceptatie is handmatig.

Systeemeisen: Windows x64 kan de officiële Microsoft Visual C++ x64 Redistributable nodig hebben (beide S103-executables importeren VCRUNTIME140.dll). Linux x64: de S103 Assistant-app vereist glibc-symbolen tot 2.43; de worker tot 2.34. Gebruik een compatibele host; brede Linux-distributieondersteuning is niet gekwalificeerd.

1. Installeer en meld je aan bij je eigen ACP-agent. Forge Remote installeert niets en logt niet namens jou in.
2. Start Forge CAD Remote en gebruik Tools → Assistant. De Assistant opent rechts naast het document; Undock maakt er een zelfstandig OS-venster van en Dock brengt het terug. Scan de geïnstalleerde agents of voeg een expliciet uitvoerbaar programma en argumenten toe via Add agent. Bekende Windows npm-adapters worden als Node + script gestart, niet via cmd.exe.
3. Klik Connect (een lokale werkmap is optioneel). Model- en reasoning-opties verschijnen wanneer de agent ze aanbiedt. Typ een bericht en gebruik Send, Stop en Disconnect. Selecteer desgewenst een bestand of map.
4. De standaard Assistant-verbinding geeft toegang tot het huidige ForgeScript-model en modellen die deze sessie maakt. De agent kan deze in het geheugen lezen, aanmaken, wijzigen en valideren. Onder Advanced connection kun je in plaats daarvan alleen-lezen of uitsluitend chat kiezen. Disconnect trekt de rechten in. Validatie geeft geen toestemming om CAD uit te voeren.
5. Agentprocessen draaien met je eigen OS-rechten, niet in een sandbox. Deel alleen wat je wilt delen.

Windows: automatische native geometrie en ACP-procestests zijn geen handmatige GUI- of echte provideracceptatie. Meld bij feedback de exacte build-ID, agent/adapter, zichtbare status en eventuele fout zonder tokens of privébroncode. Directe live parameterbewerking en New / Replace model blijven afzonderlijke ontwikkelingen. De preview is geen release. LICENSE, NOTICE.md en LICENSES bevatten projectlicentie en bekende broncodevermeldingen; volledige distributieaudit blijft afzonderlijk nodig.

## Validatie

Laat de twee executables naast elkaar staan. De standalone `forge-validation-worker` bevat dezelfde Forge DEV-snapshot als de applicatie en draait zonder CAD-verbinding. Syntax wordt na bronwijzigingen automatisch gecontroleerd. Klik op de validatiestatus bij de bronnaam of in de statusbalk om Problems te openen; Validate model controleert de Forge-modelsemantiek in de geïsoleerde runtime. De Assistant kan dezelfde controle via `model_validate(model_id, revision)` aanvragen, de diagnose lezen en de bron corrigeren. Geen CAD-uitvoering, opslag of nieuwe SolidCraft-tab is onderdeel van validatie. Unavailable betekent dat er geen betrouwbaar resultaat is. De manifesten bevatten identiteit en checksums van beide executables en de acceptatietest. Dit blijft een ontwikkelpreview; volledige distributielicentieaudit is vereist voor een release.

## Projecten

Open `examples/projects/simple_box/cbpf/proj.yml` via File > Open Project. Open Problems en klik **Validate project**. Wijzig daarna Helper.py zonder op te slaan, selecteer model.py opnieuw en valideer. Gebruik een bovenliggende Explorer-map voor gedeelde imports uit andere modelmappen. De gewone portable preview ondersteunt projectvalidatie, niet WASM Project Run; Windows-uitvoering van meerdere bestanden is nog niet gekwalificeerd.
