# Przewodnik stylu: tapeta

Ten dokument jest źródłem prawdy dla kodu i wyglądu projektu. Jeśli coś tu
jest sprzeczne z „ogólnymi dobrymi praktykami”, wygrywa ten dokument. Zmiany
reguł robimy świadomie: osobny commit `docs(style): ...` z uzasadnieniem.

Spis treści:

1. [Zasady nadrzędne](#1-zasady-nadrzędne)
2. [Język](#2-język)
3. [Narzędzia i automatyczne sprawdzanie](#3-narzędzia-i-automatyczne-sprawdzanie)
4. [Struktura workspace i modułów](#4-struktura-workspace-i-modułów)
5. [Nazewnictwo](#5-nazewnictwo)
6. [Obsługa błędów](#6-obsługa-błędów)
7. [`unsafe`](#7-unsafe)
8. [Budżet zasobów i wydajność](#8-budżet-zasobów-i-wydajność)
9. [Współbieżność i pętla zdarzeń](#9-współbieżność-i-pętla-zdarzeń)
10. [Logowanie](#10-logowanie)
11. [Zależności](#11-zależności)
12. [Testy](#12-testy)
13. [Dokumentacja](#13-dokumentacja)
14. [Konfiguracja i ścieżki](#14-konfiguracja-i-ścieżki)
15. [Git i commity](#15-git-i-commity)
16. [Styl wizualny (TUI)](#16-styl-wizualny-tui)

---

## 1. Zasady nadrzędne

Gdy reguły się kłócą, obowiązuje ta kolejność:

1. **To jest tapeta.** Nie przyjmuje kliknięć ani klawiatury, nie ma jej
   w Alt+Tab ani na pasku i nigdy nie zasłania okien.
2. **Lekkość.** Budżet zasobów (sekcja 8) to twarde wymaganie, nie życzenie.
3. **Odporność.** Brak sieci, zawieszony czujnik czy zły wpis w konfiguracji
   nie mogą zabić programu ani zamrozić ekranu. Panel pokazuje wtedy
   ostatnią znaną wartość albo `—`.
4. **Prostota.** Wybieramy nudne, czytelne rozwiązania zamiast sprytnych.
   Abstrakcję dodajemy dopiero przy trzecim podobnym przypadku.

## 2. Język

| Co | Język |
|---|---|
| Kod: identyfikatory, komentarze, rustdoc | angielski |
| Komunikaty commitów, nazwy gałęzi | angielski |
| Dokumenty w `docs/`, README | polski |
| Teksty widoczne na tapecie | konfigurowalne, domyślnie polski |

Komentarz wyjaśnia **dlaczego**, nie **co**. Kod mówi, co robi.

## 3. Narzędzia i automatyczne sprawdzanie

Przed każdym commitem musi przejść:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- **rustfmt**: konfiguracja w `rustfmt.toml` (szerokość 100). Formatu nie
  poprawiamy ręcznie i nie dyskutujemy o nim.
- **clippy**: lints są zdefiniowane raz, w `[workspace.lints]` w głównym
  `Cargo.toml`. Każda skrzynka musi mieć `[lints] workspace = true`, bo lints
  workspace **nie są dziedziczone automatycznie**.
- Włączony jest `clippy::pedantic`. Wyjątki są wpisane w `Cargo.toml`
  z komentarzem. Lokalne `#[allow(...)]` wolno dodać tylko z uzasadnieniem
  w tej samej linii:
  ```rust
  #[allow(clippy::cast_possible_truncation)] // grid is at most 400 columns
  ```
  Lepiej użyć `#[expect(...)]`, bo ostrzeże, gdy wyjątek przestanie być
  potrzebny.
- **Toolchain**: `stable` (`rust-toolchain.toml`). `rust-version` w
  `Cargo.toml` to MSRV i podnosimy go świadomie, nie przy okazji.
- Edycja Rusta: **2024**.

## 4. Struktura workspace i modułów

```
crates/
  tapeta/          bin: konfiguracja, panele (widżety ratatui), połączenie całości
  tapeta-render/   lib: bufor ratatui → glify → bufor pikseli    (bez Waylanda)
  tapeta-wayland/  lib: layer-shell, output, bufory shm          (jedyny kontakt z kompozytorem)
  tapeta-sources/  lib: system, pogoda, rozkład jazdy            (wątki, interwały, cache)
```

Zasady:

- **Kierunek zależności jest jednokierunkowy**: `tapeta` → wszystkie,
  a biblioteki nie zależą od siebie nawzajem. Cykl oznacza zły podział.
- **Najpierw biblioteka.** Zanim napiszesz kod, sprawdź, czy dobra
  biblioteka już to robi (ADR 0002). Własny kod tylko tam, gdzie jej nie ma.
- **Logika bez I/O** (parsowanie, formatowanie, układ paneli) ma być
  testowalna bez ekranu i sieci.
- **Nowa skrzynka** tylko wtedy, gdy ma inne zależności zewnętrzne albo
  musi być testowana osobno. Inaczej wystarczy moduł.
- **Moduły**: plik `foo.rs` plus katalog `foo/`. **Nie** używamy `mod.rs`.
- **Widoczność**: domyślnie prywatne, potem `pub(crate)`, a `pub` tylko
  dla API skrzynki. Publiczne API każdej biblioteki ma być małe.
- Jeden moduł to jedno pojęcie. Plik dłuższy niż około 400 linii to sygnał
  do podziału.

## 5. Nazewnictwo

Zgodnie z [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/naming.html):

- `UpperCamelCase` dla typów i traitów, `snake_case` dla funkcji, modułów
  i zmiennych, `SCREAMING_SNAKE_CASE` dla stałych.
- Akronimy jak słowa: `CpuPanel`, `NbpRates`, `HttpClient` (nie `CPUPanel`).
- Konwersje: `as_*` (tanie, pożyczka), `to_*` (kosztowne), `into_*`
  (konsumuje).
- Gettery bez `get_`: `fn width(&self)`, nie `fn get_width(&self)`.
- Jednostki w nazwie, gdy typ ich nie niesie: `interval_secs`, `temp_c`,
  `bytes_per_sec`. Dla czasu używamy `Duration`, nie `u64`.
- Konstruktory: `new` gdy oczywisty, `with_*` / `from_*` dla wariantów,
  builder dopiero przy więcej niż 3 opcjonalnych polach.

## 6. Obsługa błędów

- **Biblioteki** (`tapeta-*`): własny `enum Error` z
  [`thiserror`](https://docs.rs/thiserror). Komunikat małymi literami, bez
  kropki na końcu: `"failed to read /proc/stat"`.
- **Binarka** (`tapeta`): [`anyhow`](https://docs.rs/anyhow) z
  `.context("...")` na granicach (start, wczytanie konfiguracji).
- `unwrap()` jest zakazany poza testami (lint `unwrap_used`). `expect` wolno
  użyć tylko dla niezmienników, z komunikatem w formie
  `expect("invariant: grid has at least one row")`.
- **Panika to bug.** Błąd źródła danych nigdy nie panikuje: logujemy go
  (sekcja 10), a panel pokazuje stan „brak danych”.
- Funkcje publiczne zwracające `Result` mają w rustdoc sekcję `# Errors`.
  Funkcje, które mogą spanikować, mają sekcję `# Panics`.

## 7. `unsafe`

- Domyślnie `unsafe_code = "deny"` dla całego workspace.
- Wyjątek jest możliwy tylko w `tapeta-wayland` i `tapeta-render`, przez
  `#[allow(unsafe_code)]` na **pojedynczym module**, i tylko gdy bezpieczna
  alternatywa w zależności nie istnieje.
- Każdy blok `unsafe` ma nad sobą komentarz `// SAFETY: ...`, który mówi,
  dlaczego warunki są spełnione.
- Każdy nowy wyjątek dostaje wpis ADR w `docs/adr/`.

## 8. Budżet zasobów i wydajność

Limity mierzone w wersji `--release` na docelowym monitorze. To rozsądne
granice, a nie cel sam w sobie: nie optymalizujemy na siłę poniżej nich.
Pomiar z 14.12.2026: CPU 0,9%, `RssAnon` 7,7 MB.

| Metryka | Budżet |
|---|---|
| RAM własny (`RssAnon`, bez buforów obrazu shm) | ≤ 20 MB |
| CPU w spoczynku (średnio z 60 s) | ≤ 1,5% jednego rdzenia |
| Wybudzenia | najwyżej 1 na sekundę, chyba że panel uzasadni więcej |
| Rozmiar binarki (release) | ≤ 10 MB |

Zasady, które pozwalają się w nim zmieścić:

- **Bez aktywnego czekania.** Program śpi w pętli zdarzeń do następnego
  timera. Nigdy `loop { sleep(...) }` w wątku renderującym.
- **Drogie odczyty rzadziej.** Lista procesów i czujniki hwmon (ok. 60 ms)
  odświeżają się co 10 s, reszta statystyk co 2 s.
- **Fonty ładowane leniwie** (`ab_glyph`). Biblioteka, która przetwarza
  wszystkie glify przy starcie, kosztuje dziesiątki MB na font zapasowy.
- **Cache glifów.** Każdy glif rasteryzujemy raz na kombinację znaku
  i stylu.
- **Gorąca ścieżka bez alokacji.** Rysowanie klatki nie alokuje. Bufory
  alokujemy przy starcie lub przy zmianie rozmiaru.
- **Rozsądne interwały.** Zegar co 1 s, statystyki systemu co 2 s, pogoda
  co 15 min lub rzadziej, kursy walut co 1 h lub rzadziej. Interwał jest
  częścią definicji źródła, nie panelu.
- **Animacje** najwyżej 1 klatka na sekundę i domyślnie wyłączone.
- Każda zmiana, która może wpłynąć na budżet, ma w opisie PR-a lub commita
  pomiar przed i po (`ps -o rss,pcpu`, `pidstat`).

## 9. Współbieżność i pętla zdarzeń

- Jedna pętla zdarzeń (`calloop`) w wątku głównym: Wayland i timery
  rysowania.
- Źródła blokujące (HTTP, wolne czujniki) działają w osobnych wątkach
  i wysyłają gotowe wartości kanałem do pętli. **Bez async runtime**
  (tokio itp.), dopóki nie będzie jasnej potrzeby, bo to megabajty
  i wątki, których nie potrzebujemy.
- Nie dzielimy stanu przez `Arc<Mutex<_>>`, jeśli wystarczy przesłać
  wiadomość.
- Każde zapytanie sieciowe ma timeout (domyślnie 10 s).

## 10. Logowanie

- [`tracing`](https://docs.rs/tracing) zamiast `println!` (lint
  `print_stdout`).
- Poziomy:
  - `error`: coś nie działa i nie naprawi się samo
  - `warn`: źródło danych zawiodło, ale spróbujemy ponownie
  - `info`: start, wybrany monitor, wczytana konfiguracja
  - `debug` / `trace`: szczegóły klatek i zapytań
- Domyślny poziom to `info`. Zmienia się go przez `RUST_LOG`.
- Działa pod systemd, więc logi idą na stderr, a journald zbiera je sam.
- Powtarzające się błędy (np. brak sieci) logujemy raz przy zmianie stanu,
  nie przy każdej próbie.

## 11. Zależności

- Wszystkie wersje są zadeklarowane raz w `[workspace.dependencies]`,
  z komentarzem, po co dana zależność jest.
- `default-features = false` i włączamy tylko potrzebne funkcje.
- Przed dodaniem zależności sprawdzamy, czy da się to zrobić w 50 liniach
  bez niej, jaki jest koszt w rozmiarze binarki i czasie kompilacji
  (`cargo bloat`, `cargo tree`) oraz czy projekt jest utrzymywany.
- **Preferujemy gotowe, utrzymywane biblioteki zamiast własnego kodu.**
  Aktualny zestaw i uzasadnienia są w ADR 0002 i w komentarzach w
  `Cargo.toml`.
- `Cargo.lock` **commitujemy** (to aplikacja).

## 12. Testy

- **Testy jednostkowe** w tym samym pliku, w `#[cfg(test)] mod tests`.
- **Testy integracyjne** w `crates/<skrzynka>/tests/`.
- **Panele testujemy migawkami tekstu.** Panel rysuje do
  `ratatui::buffer::Buffer`, który porównujemy z zapisaną migawką
  ([`insta`](https://insta.rs)). Każdy panel ma migawkę dla danych
  typowych, skrajnych (0%, 100%, bardzo długie nazwy) i dla braku danych.
- Źródła danych parsują wejście funkcją czystą (`fn parse(&str) -> ...`),
  testowaną na zapisanych próbkach `/proc`, JSON-ów z API itp.
  w `tests/fixtures/`.
- Testy nie korzystają z sieci ani z Waylanda. To, co ich wymaga, sprawdzamy
  ręcznie (sekcja „Ręczne sprawdzenie” w opisie zmiany).
- Nazwy testów opisują zachowanie: `cpu_bar_clamps_above_100_percent`.

## 13. Dokumentacja

- Każda skrzynka zaczyna się od `//!`: co robi i czego **nie** robi.
- Każdy element `pub` ma `///` (lint `missing_docs`). Pierwsze zdanie jest
  krótkie, w trybie oznajmującym: „Returns the cell at...”.
- Przykłady w rustdoc tam, gdzie API nie jest oczywiste (są też testami).
- Decyzje architektoniczne zapisujemy jako ADR w `docs/adr/NNNN-tytul.md`
  (szablon: `docs/adr/0000-template.md`). Nie usuwamy ich: nieaktualne
  oznaczamy jako „Zastąpione przez NNNN”.
- `docs/ARCHITECTURE.md` opisuje mapę systemu, a `CHANGELOG.md` zmiany
  widoczne dla użytkownika (format [Keep a Changelog](https://keepachangelog.com/pl/1.1.0/)).

## 14. Konfiguracja i ścieżki

- Format: **TOML**. Przykład z komentarzami jest w `config/tapeta.example.toml`.
- Ścieżki zgodne z XDG:
  - konfiguracja: `$XDG_CONFIG_HOME/tapeta/config.toml` (`~/.config/tapeta/`)
  - cache (pogoda, kursy): `$XDG_CACHE_HOME/tapeta/` (`~/.cache/tapeta/`)
- Każde pole ma sensowną wartość domyślną. Program startuje także bez
  pliku konfiguracji.
- Nieznany klucz to ostrzeżenie w logu, nie błąd. Zła wartość daje
  ostrzeżenie i wartość domyślną.
- Sekretów (tokenów API) nie trzymamy w repo. Konfiguracja może je czytać
  ze zmiennej środowiskowej lub pliku poza repo.

## 15. Git i commity

- Gałąź główna to `main` i zawsze się buduje i przechodzi testy.
- Nowe rzeczy robimy na gałęziach `feat/...`, `fix/...`, `docs/...`.
- Commity w formacie [Conventional Commits](https://www.conventionalcommits.org/):
  ```
  feat(grid): add damage tracking for changed cells
  fix(sources): retry weather fetch after network loss
  docs(style): allow expect() for invariants
  ```
  Typy: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`,
  `ci`, `chore`. Zakres to nazwa skrzynki bez prefiksu `tapeta-`.
- Jeden commit to jedna logiczna zmiana. Formatowanie i refaktoryzacji
  nie mieszamy z nowymi funkcjami.
- Tytuł ma najwyżej 72 znaki i jest w trybie rozkazującym. W treści piszemy
  **dlaczego**.

## 16. Styl wizualny (TUI)

Tapeta ma wyglądać jak dobrze zaprojektowany program terminalowy: spokojny,
czytelny z daleka, bez migania.

### Siatka i font

- Wszystko jest siatką znaków o stałej szerokości. Nie ma pikseli „obok”
  siatki.
- Font monospace z pełnym zestawem znaków ramek i bloków (domyślnie
  systemowy, np. JetBrains Mono, Iosevka lub DejaVu Sans Mono). Ścieżka
  jest w konfiguracji. Fontów **nie** dołączamy do repo.
- Rozmiar fontu jest tak dobrany, żeby było około 50–60 kolumn w pionie,
  czyli czytelnie z odległości biurka.
- Margines zewnętrzny to 1 komórka, odstęp między panelami 1 pusty wiersz.

### Ramki i znaki

| Element | Znaki |
|---|---|
| Ramka panelu | `┌ ─ ┐ │ └ ┘`, tytuł wpisany w górną krawędź: `┌─ CPU ───┐` |
| Podział wewnątrz | `├ ┤` |
| Pasek wartości | `█` (pełne) + `▏▎▍▌▋▊▉` (ułamki) + `░` (tło) |
| Sparkline | `▁▂▃▄▅▆▇█` |
| Brak danych | `—` w kolorze przygaszonym |

Ramki są cienkie. Grubych (`┏━┓`) i podwójnych (`╔═╗`) nie używamy.

### Kolory

Kolory pochodzą tylko z palety (tokenów) zdefiniowanej w jednym miejscu.
Panele nie zawierają kodów RGB.

| Token | Zastosowanie | Domyślnie |
|---|---|---|
| `bg` | tło | `#0f1115` |
| `fg` | tekst podstawowy | `#c8ccd4` |
| `dim` | etykiety, ramki, brak danych | `#5c6370` |
| `accent` | tytuły paneli, zegar | `#61afef` |
| `ok` | wartości w normie | `#98c379` |
| `warn` | wysokie obciążenie / temperatura | `#e5c07b` |
| `crit` | krytyczne | `#e06c75` |

- Tło `bg` ma regulowaną nieprzezroczystość (`opacity`, 0–100%, domyślnie
  0, czyli widać tapetę pulpitu). Na jasnych lub ruchliwych tapetach
  używamy 40–70%, żeby tekst `dim` był czytelny.
- Bufor jest w formacie ARGB8888 z **premultiplikowaną alfą** (wymóg
  Waylanda): kanały koloru są zawsze ≤ alfa.
- Kolor niesie informację, nie dekorację. Większość ekranu to `fg` i `dim`.
- Progi `ok`/`warn`/`crit` definiuje źródło danych (np. CPU: 70% i 90%),
  a nie panel.
- Liczby są wyrównane do prawej i mają stałą szerokość (`  7%`, ` 42%`,
  `100%`), żeby nie skakały.

### Ruch

- Domyślnie nic się nie animuje. Zmieniają się tylko wartości.
- Rotacja treści (np. nagłówki) najczęściej co 10 s, bez efektów
  przejścia.
- Opcjonalne „żywe tło” (np. Game of Life) działa z prędkością najwyżej
  1 klatki na sekundę, tylko w pustym obszarze i z kolorem `dim`.

### Teksty

- Etykiety są krótkie i pisane wersalikami: `CPU`, `RAM`, `SIEĆ`, `POGODA`.
- Jednostki zgodne z SI i polskim zapisem: `3,2 GHz`, `14,5 GB`,
  `12°C`, `1,2 MB/s`.
- Data: `pon 14 gru 2026`, godzina: `14:32` (24-godzinna).
- Za długi tekst przycinamy wielokropkiem `…`. Nie zawijamy go
  i nie rozpychamy nim panelu.
