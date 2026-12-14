# 0002. Gotowe biblioteki zamiast własnego kodu; źródła danych

- **Status:** Przyjęta
- **Data:** 2026-12-14

## Kontekst

Pierwsza wersja miała własną siatkę znaków (`tapeta-grid`) i ręczne czytanie
`/proc` i `/sys`. Decyzja właściciela projektu: **im więcej sprawdzonych
bibliotek, tym lepiej**. Nie piszemy kodu, który już istnieje w dobrej
bibliotece.

## Decyzja

| Obszar | Biblioteka | Zastąpiła |
|---|---|---|
| Widżety TUI (ramki, paski, sparkline'y, tabele, układ) | `ratatui` (bez backendu terminala) | `tapeta-grid` (usunięta) |
| Duży zegar | `tui-big-text` | — |
| CPU, RAM, czujniki, dyski, sieć, procesy | `sysinfo` | ręczny parser `/proc` |
| GPU AMD (obciążenie, VRAM, temperatury, moc, wentylator) | `amdgpu-sysfs` | ręczny odczyt sysfs |
| Rasteryzacja fontów | `ab_glyph` | `fontdue` (zob. niżej) |
| HTTP, JSON, CSV, ZIP | `ureq`, `serde`, `csv`, `zip` | — |
| Ścieżki XDG, rozmiary | `dirs`, `humansize` | — |
| Polskie nazwy dni i miesięcy | `chrono` (`unstable-locales`) | — |

Renderer rysuje `ratatui::buffer::Buffer` do bufora pikseli. Własny kod
zostaje tylko tam, gdzie żadna biblioteka tego nie robi: powierzchnia
layer-shell, mieszanie pikseli z premultiplikowaną alfą, znaki blokowe
rysowane jako prostokąty (jak w emulatorach terminala).

### Źródła danych

- **Pogoda:** Open-Meteo (bez klucza), co 15 min.
- **Rozkład jazdy:** GTFS z wrocławskich otwartych danych przez API
  `api.open-data.cui.wroclaw.pl`, zbiór `od2/6`. Najnowszy plik jest
  pobierany automatycznie (sprawdzane co 3 h). Strona `wroclaw.pl/open-data`
  blokuje klientów nieprzeglądarkowych (FortiADC), ale API nie. Rozkład
  obowiązuje około tygodnia, więc automatyczne pobieranie jest konieczne.
- **Kierunki:** odjazdy są grupowane po **następnym przystanku**, który jest
  jednoznaczny dla każdego słupka. Etykiety („→ centrum”, „→ Magnolia”)
  nadaje konfiguracja.
- **Pozycje pojazdów** (`od3-records/data/14`): na razie nieużywane. 14.12.2026
  dane pochodziły z jednego zrzutu z 11.12 (nie były aktualizowane na żywo).

## Konsekwencje

- Mniej kodu do utrzymania, ale więcej zależności. Każda jest opisana
  w `[workspace.dependencies]`.
- `fontdue` przy ładowaniu przetwarza wszystkie glify. Noto Emoji kosztował
  przez to 26 MB, a Symbola 58 MB. `ab_glyph` czyta glify leniwie, więc
  pamięć własna programu spadła z 98 MB do 7,7 MB.
- `amdgpu-sysfs` nie kompiluje się bez domyślnej funkcji `overdrive`.
