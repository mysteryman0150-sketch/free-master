# Free Master

Własny projekt w stylu "Android w Androidzie": zarządzanie wirtualnymi systemami i sklonowanymi aplikacjami, **bez reklam i bez analityki** (z silnika usunięto wysyłanie logów i danych urządzenia). Rdzeń napisany w **Rust**, interfejs w **Kotlin + Jetpack Compose**.

Interfejs i rdzeń to oryginalny kod. Silnik wirtualizacji to otwartoźródłowy BlackBox (Apache 2.0, patrz `NOTICE`). Nie użyto żadnego kodu Virtual Master.

## Status (uczciwie)

| Część | Stan |
|---|---|
| Rdzeń w Rust (`core/`): cykl życia VM, ustawienia, limity zasobów, reguły optymalizacji, profile izolacji aplikacji, zapis/odczyt stanu, C ABI | **Działa, 29 testów przechodzi** (`cargo test`) |
| Aplikacja Android (`android/`): lista VM, tworzenie, edycja ustawień, start/pauza/stop/usuwanie, PL + EN | **Buduje się w GitHub Actions**; nie testowana na prawdziwym telefonie |
| **Silnik VM** (BlackBox, `android/blackbox/`) | **Eksperymentalny.** "Uruchom w VM" instaluje grę w wirtualnej przestrzeni i uruchamia ją tam. Może nie działać na Androidzie 16; wybrana wersja Androida, RAM i FPS nie wpływają jeszcze na silnik |

Czyli: to jest fundament i panel sterowania. Sama wirtualizacja (uruchomienie drugiego Androida, izolacja binder/SELinux, grafika gościa) to najtrudniejsza część i jeszcze jej nie ma. Wszystkie ustawienia i reguły poniżej są polityką, którą silnik dopiero zacznie stosować.

## Wersje Androida i ustawienia VM

Wersje gościa: **5, 7, 8, 9, 10, 11, 12, 13** (każda ma minimalne RAM, np. Android 12/13 co najmniej 1536 MB).

Ustawienia każdej VM: pamięć RAM, limit dysku, liczba rdzeni CPU (1-8), priorytet CPU, maks. FPS (15-144), renderer (Auto / Vulkan / OpenGL ES / Software), rozdzielczość i DPI, dźwięk, sieć (współdzielona / bez sieci), GPS (wyłączony / prawdziwy / fałszywy, współrzędne w rdzeniu), wspólny schowek, wspólny folder, działanie w tle, automatyczny start, oraz opcje oszczędzania opisane niżej. Fałszywy GPS ma na razie tylko wsparcie w rdzeniu, bez pól w interfejsie.

## Optymalizacje (w rdzeniu)

- **Budżet RAM:** VM-y razem nie przekroczą połowy pamięci telefonu. Wstrzymane VM-y nadal zajmują pamięć i są liczone.
- **Presety** (Zrównoważony / Wydajność / Oszczędzanie baterii): dobierają RAM, rdzenie, FPS, rozdzielczość, DPI i priorytet na podstawie tego, co ma telefon.
- **Zwalnianie przy gorącym telefonie:** gdy system zgłasza ciepło, FPS spada do 45, a przy gorącym do 30, i o połowę rdzenie.
- **Oszczędzanie baterii:** poniżej wybranego procentu (bez ładowania) FPS jest ograniczany do 30.
- **Auto-pauza bezczynnych VM:** po wybranym czasie bez aktywności VM jest wstrzymywana (VM działające w tle nie są wstrzymywane). Interfejs liczy bezczynność od uruchomienia; zgłaszanie prawdziwej aktywności użytkownika dojdzie z silnikiem (`fm_touch`).
- **Zwalnianie pamięci po wstrzymaniu:** hak `trim_memory` w silniku.

Rdzeń wylicza "efektywny FPS" i "efektywne rdzenie" i pokazuje je w interfejsie. Zastosuje je silnik.

## Budowanie

Rdzeń (działa tu i teraz):

```
cd core && cargo test
```

### APK, sposób 1: na komputerze

1. Zainstaluj Android Studio (SDK) oraz NDK (SDK Manager, zakładka SDK Tools, "NDK (Side by side)").
2. Zainstaluj Rust (rustup.rs) i `cargo install cargo-ndk`.
3. W folderze projektu: `./build-android.sh` (buduje `libfree_master_core.so` do `android/app/src/main/jniLibs`).
4. Otwórz folder `android` w Android Studio, poczekaj na synchronizację Gradle.
5. Menu Build, Build APK(s). Plik: `android/app/build/outputs/apk/debug/app-debug.apk`
   (albo w terminalu: `cd android && ./gradlew assembleDebug`).
6. Skopiuj APK na telefon i zainstaluj (zezwól na instalację z nieznanych źródeł) albo `adb install app-debug.apk`.

Wersja `release` wymaga podpisania własnym kluczem; do własnych testów wystarczy `debug`.

### APK, sposób 2: bez instalowania czegokolwiek (GitHub)

Każdy push uruchamia workflow `.github/workflows/build-apk.yml`: zakładka Actions, ostatnie uruchomienie "build-apk", na dole artefakt `free-master-debug-apk` (w środku `app-debug.apk`). Można go też uruchomić ręcznie (Run workflow).

## Struktura

```
core/src/config.rs     konfiguracja VM, enumy, walidacja, ustawienia jako tekst key=value
core/src/optimize.rs   presety, efektywny FPS/rdzenie, budżet RAM
core/src/manager.rs    maszyna stanów, budżet RAM, auto-pauza, aplikacje, zapis/odczyt, GuestEngine
core/src/ffi.rs        C ABI (wołane z Kotlina przez JNA)
core/src/json.rs       mały zapis JSON dla UI
android/               aplikacja Compose
```

Format zapisu stanu to v2. Stan zapisany starszą wersją (v1) jest odrzucany i aplikacja zaczyna od pustej listy.

## Co dalej (kolejność ma sens)

1. Wybrać podejście do silnika: (a) klonowanie na poziomie aplikacji (hooki, jak VirtualApp), (b) Android Virtualization Framework (tylko nowsze telefony), (c) pełny własny kontener. To decyzja, która wyznacza resztę projektu.
2. Zaimplementować `GuestEngine` dla wybranego podejścia i testować na prawdziwych telefonach.
3. Dopiero potem rendering, wirtualne kamery, pola do fałszywego GPS w interfejsie itd.

## Uwaga o telemetrii

Oryginalny BlackBox domyślnie wysyłał logi i dane urządzenia na zewnętrzny serwer. W Free Master ta funkcja jest usunięta (zmiany opisane w `NOTICE`).
