# tapeta

Tekstowa (w stylu TUI) tapeta ze statystykami dla Waylanda i KDE Plasma,
pomyślana dla pionowego drugiego monitora. Jest lekka, nie przyjmuje
kliknięć i nie przeszkadza oknom.

Pokazuje zegar, CPU (z rdzeniami), pamięć, GPU, sieć, dyski, procesy,
pogodę we Wrocławiu oraz odjazdy tramwajów z Pl. Strzegomskiego i Smoleckiej,
z podziałem na kierunki.

```sh
cargo run --release -p tapeta -- --list-outputs          # nazwy monitorów
cargo run --release -p tapeta -- --output HDMI-A-2       # tapeta na monitorze
```

Najważniejsze opcje:

| Opcja | Domyślnie | Opis |
|---|---|---|
| `--output NAZWA` | wybór kompozytora | monitor |
| `--columns N` | 72 | szerokość w znakach (więcej, to mniejsza czcionka) |
| `--opacity 0-100` | 0 | przyciemnienie całego tła |
| `--panel-opacity 0-100` | 80 | tło paneli (czytelność) |
| `--city`, `--lat`, `--lon` | Wrocław | pogoda |
| `--stop "NAZWA"` (wiele razy) | Pl. Strzegomski, Smolecka | przystanki |
| `--direction "NASTĘPNY=ETYKIETA"` | → centrum / → Magnolia | podpisy kierunków |

Rozkład GTFS pobiera się sam z API otwartych danych Wrocławia do
`~/.cache/tapeta/gtfs/`.

## Budowanie

```sh
cargo build --release
cargo run -p tapeta
```

Przed commitem:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Struktura

```
crates/
  tapeta/          program: konfiguracja, panele (widżety ratatui), połączenie wszystkiego
  tapeta-render/   bufor ratatui → bufor pikseli (ab_glyph)
  tapeta-wayland/  powierzchnia layer-shell na wybranym monitorze
  tapeta-sources/  źródła danych: system, pogoda, rozkład jazdy
config/            przykładowa konfiguracja
docs/              STYLE.md, ARCHITECTURE.md, decyzje (adr/)
packaging/         usługa systemd do autostartu
```

## Dokumentacja

- [Przewodnik stylu](docs/STYLE.md): kod, budżet zasobów, wygląd
- [Architektura](docs/ARCHITECTURE.md): przepływ danych i plan
- [Decyzje (ADR)](docs/adr/)
