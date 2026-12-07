# Forge CAD Remote — portable Native developer preview

Deze variant bevat de native editor en vertrouwde lokale ForgeScript-uitvoering, niet de Assistant of afzonderlijke WASM-validator. Geen installer of systeem-Python nodig. Begin met [user_manual.md](user_manual.md). Zie [developer_manual.md](developer_manual.md) voor ontwikkelbuilds en lokale control API.

Controleer manifest.json: status experimental-native-preview, platform, exacte app/Runtime/Forge-revisies, SolidCraft-doelversie en binary_sha256. Help → About en BUILD_ID.txt tonen de unieke ontwikkelbuild. De daadwerkelijk verbonden SolidCraft-versie wordt afzonderlijk vastgesteld.

Open examples/box.py, verbind met de bijbehorende SolidCraft CLI en klik Run. Verwacht een nieuwe CAD-tab; het oorspronkelijke ontwerp blijft behouden. Native is uitsluitend voor vertrouwde lokale bron en is geen sandbox. De native-headless-evidence.json bevat de daadwerkelijke geometriekwalificatie. Windows GUI-acceptatie blijft handmatig.

Zie de systeemeisen in [user_manual.md](user_manual.md); portable betekent geen installer, niet dat alle OS-runtimebibliotheken zijn meegeleverd.

[CHANGELOG.md](CHANGELOG.md) beschrijft productwijzigingen. [LICENSE](LICENSE), [NOTICE.md](NOTICE.md) en LICENSES/ bevatten projectlicentie en bekende broncodevermeldingen. Volledige distributieaudit blijft een releasevoorwaarde. Dit is een ontwikkelpreview, geen getagde release.
