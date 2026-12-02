# User manual — Forge CAD Remote Native preview

## 1. Wat is deze preview?

Dit is een portable ontwikkelversie voor de eerste handmatige acceptatie. Geen installer, geen systeemwijzigingen door een installer en geen aparte Python- of Forge-plugin-installatie nodig. De ZIP bevat de editor, ingebouwde Forge-runtime, voorbeelden en kwalificatiebewijs. SolidCraft 0.53.0 en de bijbehorende CLI zijn afzonderlijke vereisten. De Windows GUI moet nog handmatig worden geaccepteerd; een groen headless rapport is geen Windows GUI-test.

Gebruik uitsluitend vertrouwde lokale Python-modellen: de Native runtime is geen sandbox. Werk bij de eerste test met een nieuw, niet-kritisch SolidCraft-document en bewaar belangrijk werk eerst.

## 2. Download en uitpakken

Open de geslaagde preview-run van de [Remote CI](https://github.com/brainboxemb/tool.cad.forge.remote/actions) en download `forge-cad-remote-preview-Windows-X64` onder Artifacts (GitHub-aanmelding kan vereist zijn). Gebruik alleen een run waarin de Linux full-gate én Windows platform-gate geslaagd zijn. Pak de hele ZIP uit in een eigen map. Controleer in `manifest.json` de platformwaarde Windows, SolidCraft-versie en exacte revisies. Bij twijfel controleer je de SHA-256 in PowerShell vanuit de uitgepakte map:

```powershell
Get-FileHash .\forge-cad-remote.exe -Algorithm SHA256
```

De hash moet gelijk zijn aan `binary_sha256` in het manifest. Er is geen publieke stabiele release; gebruik geen willekeurig CI-bewijsartifact als executable.

## 3. Starten

1. Zorg dat SolidCraft 0.53.0 en de bijbehorende `solidcraft-cli.exe` beschikbaar zijn. Gebruik de volledige paden naar jouw installatie of uitgepakte SolidCraft-versie.
2. Start de desktop met control ingeschakeld (of configureer de bestaande desktop control channel):

```powershell
& 'C:\pad\naar\solidcraft.exe' --control 7878
```

3. Start de uitgepakte `forge-cad-remote.exe`. Selecteer **Native**, vul bij CLI het volledige pad naar `solidcraft-cli.exe` in en bij Port `7878` (of de daadwerkelijk gebruikte poort).
4. Open `examples/box.py`. Klik **Connect**, wacht op een geslaagde verbinding en klik **Build**. De editor voert bij Open geen code uit.
5. SolidCraft opent een nieuw tabblad met een box van 20 × 10 × 5 mm (1000 mm³). Het vooraf geopende ontwerp blijft ongewijzigd. Verbind opnieuw vóór iedere build.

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

Sla gewijzigde Python-code op met Save As voordat je een volgend bestand opent. De Open-knop is geblokkeerd zolang er onopgeslagen wijzigingen zijn. Gebruik verschillende bestandsnamen voor experimenten. Een geslaagde build opent telkens een nieuw tabblad; een bestaand tabblad live bijwerken is nog niet ondersteund.

## 5. Problemen en feedback

- Connect mislukt: controleer Native-modus, CLI-pad, SolidCraft-versie, de actieve desktop en control-poort. De CLI leest standaard de SolidCraft-control-token uit het tokenbestand van die poort. Start Remote onder dezelfde Windows-gebruiker. Als je bewust `SOLIDCRAFT_CONTROL_TOKEN` gebruikt, moet diezelfde waarde in de omgeving van Remote beschikbaar zijn; deel deze nooit in een issue. Verbind opnieuw nadat je de oorzaak hebt hersteld.
- Build niet actief: controleer de verbinding en of de editor niet leeg is. Na een build is opnieuw verbinden nodig.
- Build mislukt: kopieer de tekst uit Build output; kijk of het bestaande SolidCraft-ontwerp behouden is. Geen automatische retry.
- Startprobleem: start vanuit PowerShell om eventuele terminalmeldingen te zien. Deel de melding in plaats van beveiligingsinstellingen uit te schakelen.

Vermeld bij een issue het manifest (zonder geheime gegevens), Windows-versie, model of minimale reproductie, stappen, Build output en eventueel een screenshot.

## 6. Grenzen van de preview

Eenvoudige editor, geen definitieve installer, syntax highlighting of autocomplete; geen live update van een eerder gegenereerd tabblad. Tijdelijke staging-bestanden blijven bewaard. Gebruik een lokale Windows-schijf voor de tijdelijke map; de adapter zet bestaande korte DOS-padnamen om naar volledige paden zonder SolidCraft-toegangscontrole te versoepelen. Plugin mode, WASM en macOS vallen buiten de eerste Windows-preview. Remote Control is standaard uitgeschakeld; voor geavanceerde lokale automatisering zie developer_manual.md. Een Python-installatie is alleen nodig als je zelf ontwikkeltools wilt gebruiken.
