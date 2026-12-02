# Forge CAD Remote — experimentele Native-preview

Deze testversie is bedoeld voor vertrouwde, lokale Forge-modellen met SolidCraft 0.53.0. Er is geen externe Python-installatie of Forge-plugin nodig. SolidCraft zelf en de bijbehorende CLI zijn niet meegeleverd.

## Windows starten

1. Pak de volledige ZIP uit in een eigen map. Start SolidCraft 0.53.0 met desktop control op poort 7878, bijvoorbeeld vanuit PowerShell: `& 'C:\pad\naar\solidcraft.exe' --control 7878` (vervang het pad).
2. Start `forge-cad-remote.exe`. Selecteer Native mode, vul het volledige pad naar `solidcraft-cli.exe` en poort 7878 in.
3. Open `examples/box.py`. Klik Connect, dan Build.
4. SolidCraft moet een nieuw ontwerp-tabblad openen met een box van 20 × 10 × 5 mm. Het oorspronkelijke tabblad blijft ongewijzigd.
5. Test `examples/parameter_box.py`, daarna `examples/parameter_plate.py` en `examples/component_context.py`. Sla gewijzigde Python-code op voordat je een volgend bestand opent. Verbind opnieuw vóór iedere build.
6. Test `examples/invalid_box.py`: de foutmelding moet verschijnen zonder dat het actieve SolidCraft-ontwerp verandert.

Op Linux: na uitpakken zo nodig `chmod +x forge-cad-remote`; start de overeenkomstige SolidCraft-host en CLI.

## Bekende beperkingen

- Dit is een debug-preview, geen release. Plugin mode is niet beschikbaar voor echte modellen.
- Iedere succesvolle Native-build opent een nieuw SolidCraft-tabblad vanuit een geïsoleerde staging-file. Geen live update van het bestaande tabblad. Tijdelijke ontwerpbestanden worden bewaard zodat SolidCraft ze kan blijven openen.
- De editor is voorlopig eenvoudig; syntax highlighting, autocomplete, undo/close-workflow en definitieve vormgeving vallen buiten de eerste acceptatie.
- Gebruik alleen vertrouwde code; geen beveiligde Python-sandbox. Remote-control is standaard uitgeschakeld. Geef onbekende clients geen toegang.
- De CI-kwalificatie voor Windows controleert het echte uitvoerbare bestand en native CAD-geometrie; de grafische Windows-acceptatie is expliciet deze handmatige test.

`manifest.json` bevat de exacte Remote- en runtime-revisies, hostversie en SHA-256 van het uitvoerbare bestand. Meld bij problemen het model, het uitvoerveld en zo mogelijk een screenshot. 
