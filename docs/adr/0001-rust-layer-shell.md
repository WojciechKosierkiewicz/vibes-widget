# 0001. Własna tapeta w Ruście na wlr-layer-shell

- **Status:** Przyjęta
- **Data:** 2026-12-14

## Kontekst

Chcemy na pionowym drugim monitorze tekstowy dashboard w stylu TUI, który
zachowuje się jak tapeta (brak kliknięć, pod oknami, poza Alt+Tab) i prawie
nie zużywa zasobów. Środowisko: Fedora, KDE Plasma 6.8, Wayland.

## Decyzja

Piszemy własny program w Ruście, który rysuje przez `wlr-layer-shell`
(`smithay-client-toolkit`) z renderowaniem programowym siatki znaków.

## Konsekwencje

- Mamy pełną kontrolę nad zużyciem zasobów: kilka MB RAM, rysowanie tylko
  zmian.
- Nie potrzebujemy reguł okien KWin, bo powierzchnia z definicji nie jest
  oknem.
- Więcej kodu do utrzymania: renderowanie fontów, HiDPI, podłączanie
  monitorów.

### Do sprawdzenia w kroku 1

- **Przezroczystość dla kliknięć na KWin.** Pusty input region na warstwie
  Background powinien przepuszczać kliknięcia do pulpitu, ale dostępne
  źródła tego nie potwierdzają. Starsze zgłoszenie KDE (bug 450904,
  era Plasmy 5) twierdzi, że KWin tego nie obsługuje. Trzeba to sprawdzić
  na Plasmie 6.8.
- **Kolejność względem pulpitu Plasmy: ROZSTRZYGNIĘTE (2026-12-14, Plasma 6.8.4).**
  Warstwa Background ląduje **pod** tapetą `plasmashell` i jest niewidoczna.
  Domyślnie używamy więc warstwy **Bottom**: nad pulpitem, pod oknami.

### Wyniki kroku 1 (2026-12-14)

- Monitor docelowy: `HDMI-A-2` (DELL P2425H, 1920×1080 obrócony do 1080×1920, skala 1).
  Drugi monitor `DP-1` to ultrawide 2560×1080.
- Font Hack, 56 kolumn, komórka 19×38 px, siatka 56×50.
- Release, pełne przerysowanie co 1 s: CPU ≈ 0% (poniżej 0,03 s czasu CPU na 30 s),
  RSS 23 MB, z czego 16 MB to bufory shm (2 × 1080·1920·4 B). Pamięć własna procesu
  to około 7 MB. Budżet z STYLE.md §8 trzeba doprecyzować: liczymy RSS bez shm
  albo przechodzimy na jeden bufor.

## Rozważone alternatywy

- **Conky**: zaprojektowany pod X11. Na Waylandzie działa częściowo (backend
  layer-shell z ograniczeniami) albo przez XWayland jako zwykłe okno.
- **Eww**: dobre dopasowanie, ale wolny rozwój projektu.
- **Quickshell**: aktywny i natywny dla Wayland, ale wymaga nauki QML,
  a przy czystym tekście nie wykorzystamy jego możliwości.
- **Terminal (foot) + skrypt w Pythonie + reguły okien KWin**: najprostsze,
  ale to nadal okno, więc kliknięcia nie przechodzą, a zużycie jest wyższe.
- **Wtyczka tapety Plasmy (QML)**: prawdziwa tapeta, ale wiąże nas
  z `plasmashell`, a błąd może wywrócić cały pulpit.
