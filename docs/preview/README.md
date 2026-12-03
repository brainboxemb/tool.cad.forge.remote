# Forge CAD Remote — portable developer preview

Geen installer. Start met [user_manual.md](user_manual.md) voor de eerste Windows-test. Gebruik [developer_manual.md](developer_manual.md) voor bouwen uit broncode, CI, architectuur en lokale Remote Control API. De exacte versie en hash staan in manifest.json; native-headless-evidence.json bevat het geometriebewijs. Windows GUI-acceptatie is handmatig.

[CHANGELOG.md](CHANGELOG.md) beschrijft de wijzigingen in deze preview. Gebruik manifest.json om de exacte geteste revisie te identificeren; de preview is geen versie-release.

## Versie identificeren

Open Help → About en gebruik Copy build information. `manifest.json` en `BUILD_ID.txt` bevatten de unieke ontwikkelbuild-ID, de Forge-stap, de exacte applicatie- en Runtime-revisies en het Actions-runnummer. Bewaar deze ID bij feedback, ook als de gedownloade ZIP een generieke naam heeft. De SolidCraft-doelversie is niet de gemeten versie van de verbonden applicatie. Deze kandidaat bevat Forge DEV Step0063, SolidCraft-doelversie 0.54.1, de Named/Dimensions/Key-parameterweergave en gestructureerde Communication-tijdlijn. De bestaande parameterbewerking maakt nog een nieuwe CAD-tab; directe bewerking en New / Replace model zijn niet beschikbaar. De optionele inkomende MCP-server en Assistant zijn niet opgenomen. Handmatige Windows-acceptatie blijft nodig.

2026-12-03 — Integrated Step0062/0.54.1 editor and preview gate 47097736451 passed Linux job 144223084536 and Windows job 144226406441, exact head 4e7f86031057da9ddc7eba6b56471dac501362fb. Windows portable artifact 15715286839 delivered to maintainer; manual feedback recorded in #65/#66/#67. Optional MCP GUI 47095851325 separately passed region grant revocation and AI-origin guard; optional incoming MCP not included in portable preview. Preserve exact artifact, no release tag. Restore fast selection; manual acceptance issues remain open as applicable.

## Licenties

Nieuwe previews bevatten LICENSE, NOTICE.md en LICENSES/ met de projectlicentie en bekende broncodevermeldingen. Afhankelijkheden behouden hun eigen licenties; een volledige distributieaudit blijft afzonderlijk nodig.

## Step0063 testen

Open `examples/component_enum.py`. De standaard `CHAMFER`-variant maakt één afgeschuinde body. Wijzig op de laatste regel `CornerType.CHAMFER` naar `CornerType.FILLET` of `CornerType.SHARP` en voer opnieuw Run uit. Enum is een Python-componentinput, geen native SolidCraft-parameterdropdown. De 21 native testgevallen omvatten deze drie varianten en numerieke parameterwijzigingen van fillet/chamfer.
