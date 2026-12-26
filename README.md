<p align="center"><img src="ui/logo.svg" width="120" alt=""></p>
<h1 align="center">Šuplík</h1>
<p align="center">Všechny vaše fotky a videa v jednom šuplíku.<br>Prohlížeč, který je v počítači sám najde a pomůže vám si je popsat štítky.</p>
<p align="center"><a href="https://github.com/hajekjiri/suplik/releases/latest"><b>Stáhnout nejnovější verzi</b></a> nebo z <a href="https://suplik.jirihajek.eu">webu Šuplíku</a></p>

![Okno Šuplíku se štítky vlevo a fotkami podle měsíců vpravo](docs/aplikace.jpg)

## Co umí

- **Najde fotky a videa sám.** Projde celý počítač i připojené disky, nebo jen složky, které vyberete. Nové, přesunuté a smazané soubory pozná hned.
- **Navrhuje štítky** podle složky, místa a měsíce focení. Místo pozná bez internetu a pojmenuje ho česky.
- **Uklidí duplicitní fotky.** Najde fotky, které máte víckrát a jsou úplně stejné, a přebytečné kopie na jedno kliknutí přesune do Koše. Jedna vždycky zůstane.
- **Ukáže fotky na mapě.** Uvidíte, kde jste fotili nejvíc, a kliknutím na místo se dostanete k fotkám odtud. Po přiblížení přibudou silnice a pak i ulice.
- **Rychle najde i staré fotky.** Vpravo je časová osa s roky a měsíci, stačí kliknout nebo táhnout.
- **Bez vás na fotky nesahá.** Neupravuje je a nikam je neposílá. Z internetu se stahuje jen podrobnější mapa, když je na ní vidět několik zemí nebo menší kus světa. Její poskytovatel přitom vidí, jaké místo si prohlížíte. Smaže jen to, co sami vyberete, a to do Koše. Štítky si ukládá zvlášť a každý den je zálohuje.
- **Aktualizuje se jedním kliknutím.** Jednou denně se podívá na GitHub, jestli nevyšla nová verze. Nic o vás ani o fotkách přitom neposílá a v Nápovědě to jde vypnout.
- **Zobrazí i fotky z iPhonu (HEIC) a RAW** bez doplňků do systému.
- **Přehraje videa** přímo v okně, i ta z novějších iPhonů (HEVC) a bez doplňků do systému. Co přehrát neumí, otevře v přehrávači, který máte v počítači.
- **Je rychlý.** 20 000 fotek projde poprvé za 0,3 s a příště za 0,04 s (měřeno na MacBooku s malými JPEG).

| Štítky u fotky | Průvodce prvním spuštěním |
| --- | --- |
| ![Fotka Notre-Dame s návrhy štítků Výlet do Paříže, Paříž a Září 2026](docs/fotka.jpg) | ![Průvodce ukazuje nálepku se štítkem na fotce](docs/pruvodce.jpg) |

![Deset tisíc fotek s časovou osou od roku 2026 do roku 2010 vpravo](docs/osa.jpg)

Klávesy `1` až `9` přidají naposledy použitý štítek, šipky přecházejí mezi fotkami, Shift označí celou řadu a Delete ji přesune do Koše.

## Spuštění

Šuplík není podepsaný placeným certifikátem, takže vás počítač při prvním spuštění bude varovat.

- **Windows 10 a 11:** otevřete `Suplik.exe`, klikněte na *Další informace* a *Přesto spustit*. Nic se neinstaluje.
- **macOS 13 a novější, Apple i Intel:** otevřete `Suplik-Mac.dmg`, přetáhněte Šuplík do složky Aplikace a otamtud ho spusťte. Potom ho v Nastavení systému, v části Soukromí a zabezpečení, povolte tlačítkem *Přesto otevřít*.
- **Linux, x86-64:** povolte souboru `Suplik-Linux.AppImage` spouštění a otevřete ho. Potřebuje FUSE (balíček `fuse3`), nebo volbu `--appimage-extract-and-run`.

## Jak je postavený

Jádro je v Rustu, okno kreslí systémový prohlížeč přes [Tauri](https://tauri.app). Rozhraní je čisté HTML, CSS a JavaScript bez závislostí.

| Kde | Co |
| --- | --- |
| `ui/` | rozhraní: `app.js` (fotky a štítky), `map.js`, `geo.js`, `streets.js` a `tiles.js` (mapa), `duplicates.js` (duplicitní fotky), `video.js` (přehrávač), `hevc.js` (videa HEVC ve Windows), `zoom.js` a `turn.js` (přiblížení a otočení fotky), `guide.js` (průvodce a prohlídka), `update.js` (kontrola nových verzí) |
| `src-tauri/src/library.rs` | průchod disku a sledování změn |
| `src-tauri/src/db.rs` | cache a štítky v SQLite |
| `src-tauri/src/duplicates.rs` | hledání a bezpečné mazání duplicitních fotek |
| `src-tauri/src/thumbs.rs` | náhledy |
| `src-tauri/src/turn.rs` | otočení fotky na cestě do okna |
| `src-tauri/src/video.rs` | údaje z hlavičky videa, jeho náhled a posílání po částech do přehrávače |
| `src-tauri/src/hevc/` | převod videí HEVC za běhu, když je okno neumí |
| `src-tauri/src/linux.rs` | přehrávání videí v Linuxu |
| `src-tauri/src/raw.rs` | hotový náhled a údaje ze souborů RAW |
| `src-tauri/src/places.rs` | souřadnice na název města, města pro mapu |
| `src-tauri/src/streets.rs` | stahování a cache podrobné mapy |
| `src-tauri/src/update.rs` | stažení, ověření a výměna za novou verzi |
| `src-tauri/src/rules.rs` | co je fotka a video, co se přeskakuje, návrh štítku podle složky |

- **Cache.** Fotka se stejnou cestou, velikostí a časem se znovu nečte. Změny hlásí systém, pro jistotu se vše projde při spuštění a pak každých 30 minut.
- **Mapa.** Podklad pro pohled z dálky je v `ui/map.bin`, vyrábí ho `tools/make_map.py` a názvy měst jsou z `places.tsv`. Od přiblížení 5 se přes něj kreslí dálnice a od 7,5 ho celý nahradí podrobná mapa. Obojí jsou vektorové dlaždice z [OpenFreeMap](https://openfreemap.org). Stahuje je jádro, jen pro to, co je právě vidět, a nechává si nejvýš 200 MB ve složce `streets`. Posílá se číslo dlaždice a `Suplik/<verze>`. Vybraná oblast je součást filtru v jádru.
- **Přesuny.** Přesunutá fotka se pozná podle velikosti a času, takže jí štítky zůstanou.
- **Otočení.** Je uložené v databázi u fotky, soubor zůstává beze změny. Okno si o otočenou fotku řekne adresou. JPEG se jen označí jinou orientací, ostatní formáty se překódují. Náhledy jsou na disku neotočené.
- **Duplicity.** Porovnávají se jen stejně velké soubory: nejdřív prvních 16 kB, celý obsah až při shodě. Ze souborů nad 64 MB, hlavně videí, se na pozadí čte jen 33 vzorků. Otisky zůstávají v databázi. Těsně před smazáním se kopie znovu porovná bajt po bajtu s tou, která zůstane.
- **Vlákna.** Disk čtou čtyři vlákna ze společné fronty, víc jich průchod zpomaluje. Náhledy se dělají na všech jádrech.
- **Cloud.** Fotky uložené jen v OneDrive nebo iCloudu se samy nestahují.
- **Aktualizace.** U každého vydání je popis s otisky souborů a podpis Ed25519. Program přijme jen to, co podpisu a otisku odpovídá, a když se výměna nepovede, zůstane původní verze.
- **Videa.** Čte se jen hlavička souboru, i přehrávač dostává video po malých částech. Přehrávání, náhledy i kodeky jsou ve Windows a na Macu věcí systému, přibalený je tam jen dekodér HEVC.
- **HEVC ve Windows.** Okno ho bez placeného doplňku neumí. Snímky proto dekóduje přibalený [rust_h265](https://github.com/roticv/rust_h265) v čistém Rustu a kodér H.264, který je součástí Windows, je hned zase zabalí. Okno je dostává po půlvteřinách, nejvýš 20 vteřin dopředu a bez dočasných souborů, zvuk AAC beze změny. Ze 4K se dělá Full HD a z HDR obyčejné barvy. Když počítač nestíhá, zůstane tlačítko pro jiný přehrávač. Jak to na daném počítači jde, zapíše `Suplik.exe --check-video video.mov vysledek.txt`.
- **Videa v Linuxu.** WebKitGTK je přehrává přes GStreamer, který vlastní protokol okna neumí. Soubor proto čte rovnou z disku doplněk od Tauri (`asset:`) a jádro oknu řekne jen cestu k videu, které zná. Doplňky GStreameru a dekodéry jsou uvnitř AppImage, vybírá a sestavuje je `tools/linux_media.sh`. Jsou to jen části pod LGPL, a proto se FFmpeg sestavuje ze zdrojových kódů. Mimo AppImage (`cargo run`) proto videa nehrají.
- **Živé fotky.** Video MOV do 5 sekund, které leží ve stejné složce jako stejnojmenná fotka HEIC nebo JPG, se neukazuje zvlášť.
- **HEIC** dekóduje na Macu systém, jinde přibalený [heifer](https://github.com/HarpeLm/Heifer).
- **Data** jsou ve Windows v `%LOCALAPPDATA%\cz.suplik.app`, na Macu v `~/Library/Application Support/cz.suplik.app`, v Linuxu v `~/.local/share/cz.suplik.app`.

## Sestavení

Potřeba je [Rust](https://rustup.rs) a [Node.js](https://nodejs.org), na Linuxu navíc balíčky z `.github/actions/setup/action.yml`. Hotový program pro systém, na kterém právě jste:

```bash
tools/build.sh dist/Suplik
```

Testy:

```bash
cd src-tauri && cargo test && node --test ../tools/test_update.mjs ../tools/test_map.mjs ../tools/test_tiles.mjs ../tools/test_zoom.mjs ../tools/test_turn.mjs ../tools/test_hevc.mjs
```

Rozhraní v prohlížeči na http://127.0.0.1:4173 (jiný port nastaví `SUPLIK_PORT`):

```bash
cd src-tauri && SUPLIK_DATA=/tmp/suplik cargo run --example dev_server -- /cesta/k/fotkam
```

## Vydání

Změny se průběžně zapisují do sekce `Unreleased` v `CHANGELOG.md`. Verze se vydá na GitHubu: Actions, Release, Run workflow a volba patch, minor nebo major:

1. Ověří se, že poslední commit v `main` prošel zkouškami.
2. Zvedne se číslo verze a programy se sestaví, každý na svém systému.
3. Podepíšou se a nahrají jako předběžné vydání.
4. Na všech třech systémech se na ně aktualizuje starší verze a zkontroluje se okno.
5. Teprve pak se vydání označí jako hlavní a nové číslo se zapíše do `main`.

Podpisový klíč je v prostředí `release` jako tajný údaj `SIGNING_KEY`: 32 bajtů Ed25519 zapsaných šestnáctkově. Veřejná část je v `src-tauri/data/update-key.pub`.

## Poděkování

Místa: [GeoNames](https://www.geonames.org), CC BY 4.0. Mapa: [Natural Earth](https://www.naturalearthdata.com), volné dílo. Ulice: © přispěvatelé [OpenStreetMap](https://www.openstreetmap.org/copyright), ODbL, © [OpenMapTiles](https://openmaptiles.org), stahované z [OpenFreeMap](https://openfreemap.org). Ukázkové fotky: [raw.pixls.us](https://raw.pixls.us), CC0. 

## Licence

Šuplík je pod licencí [MIT](LICENSE). Licence použitých knihoven a dat jsou v [ui/licenses.txt](ui/licenses.txt) a v aplikaci v Nápovědě. Změny jsou v [CHANGELOG.md](CHANGELOG.md).
