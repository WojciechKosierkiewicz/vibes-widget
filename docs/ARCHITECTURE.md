# Architektura

## Cel

`tapeta` to natywna tapeta dla Waylanda (KDE Plasma 6), która wyświetla
statystyki i informacje w stylu TUI na pionowym monitorze. Nie przyjmuje
kliknięć, nie zasłania okien i zużywa minimum zasobów. Zasady opisuje
[STYLE.md](STYLE.md).

## Przepływ danych

```
 ┌───────────────┐   kanał    ┌──────────────┐  damage   ┌───────────────┐  bufor  ┌────────────────┐
 │ tapeta-sources│ ─────────▶ │ panele       │ ────────▶ │ tapeta-render │ ──────▶ │ tapeta-wayland │
 │ (wątki,       │  wartości  │ (tapeta bin) │  siatka   │ glify → ARGB  │   shm   │ layer-shell    │
 │  interwały)   │            │ → tapeta-grid│           │               │         │ (KWin)         │
 └───────────────┘            └──────────────┘           └───────────────┘         └────────────────┘
```

1. **Źródła** (`tapeta-sources`) odświeżają dane we własnym rytmie
   i wysyłają gotowe wartości kanałem.
2. **Panele** (moduły w `tapeta`) zamieniają wartości na znaki w swoim
   prostokącie siatki (`tapeta-grid`). Siatka zaznacza zmienione komórki.
3. **Renderer** (`tapeta-render`) rysuje tylko zmienione komórki do bufora
   pikseli, korzystając z cache glifów.
4. **Wayland** (`tapeta-wayland`) przekazuje bufor kompozytorowi z damage
   tylko dla zmienionych prostokątów.

## Powierzchnia Wayland

- Protokół `zwlr_layer_shell_v1`, warstwa **Bottom** (Background na KWin
  jest pod tapetą Plasmy, zob. ADR 0001), kotwica do wszystkich krawędzi, wybrany output (np. `DP-2`).
- `keyboard_interactivity = None`.
- Pusty input region (`wl_region` bez prostokątów) daje przezroczystość
  dla kliknięć.
- Skalowanie HiDPI przez `wp_fractional_scale_v1` lub `wl_output.scale`.

Otwarte pytania są w [ADR 0001](adr/0001-rust-layer-shell.md).

## Plan

| Krok | Zakres | Gotowe, gdy |
|---|---|---|
| 1 ✅ | Powierzchnia layer-shell + napis/zegar | widać zegar na drugim monitorze, okna są nad nim, kliknięcia przechodzą |
| 2 | `tapeta-grid` + `tapeta-render`, ramki | statyczny układ paneli zgodny ze STYLE.md §16 |
| 3 | Źródła systemowe: CPU, RAM, sieć, dyski, temperatury | panele aktualizują się w budżecie zasobów |
| 4 | Konfiguracja TOML, autostart systemd | działa po zalogowaniu bez ręcznego uruchamiania |
| 5 | Panele sieciowe: pogoda, kursy NBP, GitHub | cache, praca offline |
