# Changelog

Všechny důležité změny Šuplíku. Formát vychází z [Keep a Changelog](https://keepachangelog.com/cs/1.1.0/), čísla verzí se řídí [sémantickým verzováním](https://semver.org/lang/cs/).

## [Unreleased]

### Added

- Videa. Šuplík je najde stejně jako fotky, zařadí je mezi ně podle data a jdou popsat štítky, vyhledat i smazat do Koše. Vlevo přibyla položka Videa.
- Přehrávání videí přímo v Šuplíku. Když některé přehrát neumí, otevře ho tlačítkem v přehrávači, který máte v počítači.
- Videa z novějších iPhonů (HEVC) se ve Windows přehrají rovnou v Šuplíku, žádný placený doplněk není potřeba. Mají i náhled. Když počítač na 4K nestačí, nabídne Šuplík jiný přehrávač.
- Živé fotky z iPhonu se ukážou jednou a tlačítkem Živá fotka se rozhýbou. Při mazání Šuplík upozorní, že do Koše půjde i jejich krátké video.
- Duplicitní fotky. Šuplík sám najde fotky, které máte v počítači víckrát a jsou úplně stejné, a na jedno kliknutí přesune přebytečné kopie do Koše. Jedna vždycky zůstane a převezme i štítky ostatních. Kopie na jiném disku nebo v cloudu bývá záloha, proto se ke smazání sama nenavrhne.
- Duplicity hlídá Šuplík i u videí a u otevřené fotky nebo videa je vidět, jestli je máte ještě někde jinde.
- Mapa míst, kde fotky vznikly. Nahoře přepněte z Fotky na Mapa: z dálky barvy ukazují, kde je kolik fotek, po přiblížení uvidíte náhledy. Kliknutím na místo ukážete fotky a videa odtud.
- Na mapě platí i vybraný štítek nebo hledání.
- Po přiblížení přibudou na mapě dálnice, pak další silnice a nakonec ulice s názvy. Tahle podrobnější mapa se stahuje z internetu, jakmile je vidět jen několik zemí nebo menší kus světa, a její poskytovatel vidí, jaké místo si prohlížíte. Fotky zůstávají v počítači. Bez internetu zůstane jednodušší mapa.
- Otevřenou fotku si můžete přiblížit: lupou vpravo nahoře, kolečkem myši, dvěma prsty nebo dvojklikem. V malém okénku je vidět, kterou část fotky si právě prohlížíte.
- Otevřenou fotku můžete otočit tlačítkem vpravo nahoře nebo klávesou R. Hned se to uloží a otočená je pak v celém Šuplíku. Soubor s fotkou se nezmění.

### Changed

- Na časové ose vpravo je pořád vidět čára, která ukazuje, kde zrovna jste.
- U fotky nebo videa je teď napsáno, jestli datum říká, kdy vznikly, nebo jen kdy byl uložen jejich soubor.

## [1.0.0] - 2026-12-25

### Added

- Aktualizace jedním kliknutím. Šuplík novou verzi stáhne, ověří její podpis, vymění se a znovu se otevře.

### Changed

- Nové verze se hledají a stahují z GitHubu.
- Na Macu se Šuplík stahuje jako obraz disku (DMG), ze kterého se přetáhne do složky Aplikace.

### Fixed

- Na malé obrazovce okno přesahovalo pod hlavní panel. Teď se otevře přes celou plochu.

## [0.3.0] - 2026-12-25

### Added

- Upozornění na novou verzi s přehledem novinek. Šuplík se podívá jednou denně a v Nápovědě to jde vypnout.
- Tlačítko „Zjistit novou verzi“ v Nápovědě.

## [0.2.0] - 2026-12-25

### Added

- Časová osa s roky a měsíci místo posuvníku. Kliknutím nebo tažením se dá skočit ke starším fotkám.
- Mazání fotek do Koše, jednotlivě i hromadně, s potvrzením. Fotka obnovená z Koše se vrátí i se štítky.
- Klávesa Delete pro mazání, Shift s šipkami pro výběr a Page Up a Page Down pro posun.
- Číslo verze a licence použitých knihoven v nápovědě.
- Licence MIT.

### Changed

- Výběr se Shiftem jde dalším kliknutím prodloužit i zkrátit.
- Při rychlém posunu se nenačítají náhledy, které jen probliknou kolem.

### Fixed

- Náhledy zmizely, když se člověk vrátil k fotkám, které už jednou viděl.
- Náhled, který se napoprvé nepovedl načíst, se zkusí znovu.
- Poškozená fotka mohla nechat dlaždici navždy prázdnou.

## [0.1.0] - 2026-12-25

### Added

- Hledání fotek v celém počítači nebo ve vybraných složkách a sledování změn na disku.
- Štítky a jejich návrhy podle složky, místa a měsíce focení.
- Zobrazení fotek HEIC a RAW bez doplňků do systému.
- Průvodce prvním spuštěním, prohlídka aplikace a nápověda.
- Verze pro Windows, Mac a Linux.

[Unreleased]: https://github.com/hajekjiri/suplik/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/hajekjiri/suplik/compare/v0.3.0...v1.0.0
[0.3.0]: https://github.com/hajekjiri/suplik/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/hajekjiri/suplik/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/hajekjiri/suplik/releases/tag/v0.1.0
