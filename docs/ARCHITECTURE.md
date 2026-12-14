# Architektura

## Cel

`tapeta` to natywna tapeta dla Waylanda (KDE Plasma 6), która wyświetla
statystyki i informacje w stylu TUI na pionowym monitorze. Nie przyjmuje
kliknięć, nie zasłania okien i zużywa minimum zasobów. Zasady opisuje
[STYLE.md](STYLE.md).

## Przepływ danych

```
 tapeta-sources                     tapeta (bin)                tapeta-render           tapeta-wayland
 ┌──────────────────────┐ kanały   ┌─────────────────────┐     ┌──────────────────┐    ┌──────────────┐
 │ system  (co 2/10 s)  │────────▶ │ Dashboard           │     │ Buffer ratatui → │    │ layer-shell  │
 │ pogoda  (wątek 15 m) │────────▶ │  panele = widżety   │───▶ │ tła, glify,      │──▶ │ warstwa      │
 │ rozkład (wątek 3 h)  │────────▶ │  ratatui → Buffer   │     │ znaki blokowe    │    │ Bottom, shm  │
 └──────────────────────┘          └─────────────────────┘     └──────────────────┘    └──────────────┘
```

1. **Źródła** (`tapeta-sources`): statystyki systemu (`sysinfo`,
   `amdgpu-sysfs`) są czytane w pętli głównej. Pogoda (Open-Meteo) i rozkład
   jazdy (GTFS z API otwartych danych Wrocławia) działają w osobnych wątkach
   i wysyłają gotowe wartości kanałem.
2. **Panele** (`tapeta/src/dashboard.rs`) składają widżety ratatui (Block,
   LineGauge, Sparkline, Table, BigText) w `Buffer`.
3. **Renderer** (`tapeta-render`) najpierw rysuje tła komórek
   z nieprzezroczystością paneli, potem glify (`ab_glyph` z fontem
   zapasowym na symbole). Znaki blokowe rysuje jako prostokąty.
4. **Wayland** (`tapeta-wayland`) przekazuje bufor kompozytorowi co sekundę.

## Odjazdy

- Przystanki: `--stop` (domyślnie Pl. Strzegomski i Smolecka). Każdy ma
  własną kolumnę.
- Kierunki: odjazdy są grupowane po następnym przystanku, a etykiety
  pochodzą z `--direction "NASTĘPNY=ETYKIETA"` (domyślnie „→ centrum”
  i „→ Magnolia”).
- Szczegóły i uzasadnienie są w [ADR 0002](adr/0002-biblioteki-i-zrodla-danych.md).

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
| 2 ✅ | Renderer bufora ratatui, ramki, motyw | układ paneli zgodny ze STYLE.md §16 |
| 3 ✅ | Źródła systemowe: CPU, RAM, GPU, sieć, dyski, temperatury, procesy | panele aktualizują się w budżecie zasobów |
| 4 | Konfiguracja TOML, autostart systemd | działa po zalogowaniu bez ręcznego uruchamiania |
| 5 ✅ | Pogoda (Open-Meteo), odjazdy tramwajów z podziałem na kierunki | cache GTFS, praca offline |
| 6 | Kursy NBP, GitHub, pozycje pojazdów na żywo (gdy API zacznie się aktualizować) | — |
