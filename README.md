# tapeta

Tekstowa (w stylu TUI) tapeta ze statystykami dla Waylanda i KDE Plasma,
pomyślana dla pionowego drugiego monitora. Jest lekka, nie przyjmuje
kliknięć i nie przeszkadza oknom.

> Status: krok 1 gotowy, ekran testowy (zob. [architektura](docs/ARCHITECTURE.md)).

```sh
cargo run --release -p tapeta -- --list-outputs        # nazwy monitorów
cargo run --release -p tapeta -- --output HDMI-A-2     # ekran testowy
cargo run --release -p tapeta -- --output HDMI-A-2 --opacity 50  # przyciemnione tło
```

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
  tapeta/          program: konfiguracja, panele, połączenie wszystkiego
  tapeta-grid/     siatka znaków, style, śledzenie zmian (czysta logika)
  tapeta-render/   rasteryzacja glifów do bufora pikseli
  tapeta-wayland/  powierzchnia layer-shell na wybranym monitorze
  tapeta-sources/  źródła danych (system, pogoda, kursy…)
config/            przykładowa konfiguracja
docs/              STYLE.md, ARCHITECTURE.md, decyzje (adr/)
packaging/         usługa systemd do autostartu
```

## Dokumentacja

- [Przewodnik stylu](docs/STYLE.md): kod, budżet zasobów, wygląd
- [Architektura](docs/ARCHITECTURE.md): przepływ danych i plan
- [Decyzje (ADR)](docs/adr/)
