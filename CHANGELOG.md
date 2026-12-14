# Changelog

Format: [Keep a Changelog](https://keepachangelog.com/pl/1.1.0/),
wersjonowanie: [SemVer](https://semver.org/lang/pl/).

## [Unreleased]

### Dodane
- Szkielet workspace, przewodnik stylu, architektura, ADR 0001.
- Powierzchnia layer-shell na wybranym monitorze (warstwa Bottom), przezroczyste tło.
- Pulpit: zegar, CPU z rdzeniami, pamięć, GPU AMD, sieć, dyski, procesy.
- Pogoda z Open-Meteo: teraz, wykres 24 h, 3 kolejne dni.
- Odjazdy tramwajów z GTFS (API otwartych danych Wrocławia, pobierany automatycznie),
  kilka przystanków, podział na kierunki.
- Fonty zapasowe dla symboli, znaki blokowe rysowane bez prążków.

### Zmienione
- Własną siatkę i parser `/proc` zastąpiły `ratatui`, `sysinfo` i `amdgpu-sysfs` (ADR 0002).
- `fontdue` → `ab_glyph`: pamięć spadła z 98 MB do 7,7 MB.
