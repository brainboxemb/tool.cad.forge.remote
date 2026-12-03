# Forge CAD Remote — portable developer preview

Geen installer. Start met [user_manual.md](user_manual.md) voor de eerste Windows-test. Gebruik [developer_manual.md](developer_manual.md) voor bouwen uit broncode, CI, architectuur en lokale Remote Control API. De exacte versie en hash staan in manifest.json; native-headless-evidence.json bevat het geometriebewijs. Windows GUI-acceptatie is handmatig.

[CHANGELOG.md](CHANGELOG.md) beschrijft de wijzigingen in deze preview. Gebruik manifest.json om de exacte geteste revisie te identificeren; de preview is geen versie-release.

## Versie identificeren

Open Help → About en gebruik Copy build information. `manifest.json` en `BUILD_ID.txt` bevatten de unieke ontwikkelbuild-ID, de Forge-stap, de exacte applicatie- en Runtime-revisies en het Actions-runnummer. Bewaar deze ID bij feedback, ook als de gedownloade ZIP een generieke naam heeft. De SolidCraft-doelversie is niet de gemeten versie van de verbonden applicatie. Deze kandidaat bevat Forge DEV Step0062, SolidCraft-doelversie 0.54.1, parameterbewerking, Comment/Uncomment en Regions. De optionele inkomende MCP-server is niet opgenomen. Handmatige Windows-acceptatie blijft nodig.
