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
- **Kolejność względem pulpitu Plasmy.** Czy warstwa Background jest nad,
  czy pod tapetą `plasmashell`? Jeśli pod, używamy warstwy Bottom.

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
