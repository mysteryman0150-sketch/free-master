# Free Master

Własny projekt w stylu "Android w Androidzie": zarządzanie wirtualnymi systemami i sklonowanymi aplikacjami, **bez reklam i bez analityki** (manifest nie ma nawet uprawnienia INTERNET). Rdzeń napisany w **Rust**, interfejs w **Kotlin + Jetpack Compose**.

To jest oryginalny kod, nie kopia Virtual Master.

## Status (uczciwie)

| Część | Stan |
|---|---|
| Rdzeń w Rust (`core/`): cykl życia VM, limit RAM, limity dysku, profile izolacji aplikacji, zapis/odczyt stanu, C ABI | **Działa, 18 testów przechodzi** (`cargo test`) |
| Aplikacja Android (`android/`): lista VM, tworzenie, start/pauza/stop/usuwanie, PL + EN | **Napisana, nie zbudowana ani nie uruchomiona** (brak Android SDK w środowisku, w którym powstała) |
| **Silnik uruchamiający gościnny Android** (trait `GuestEngine`) | **NIE ZAIMPLEMENTOWANY.** Przycisk "Uruchom" zwraca błąd "guest engine not implemented yet" |

Czyli: to jest fundament i panel sterowania. Sama wirtualizacja (uruchomienie drugiego Androida, izolacja binder/SELinux, grafika gościa) to najtrudniejsza część i jeszcze jej nie ma.

## Co jest inaczej niż w Virtual Master

- Zero reklam, zero sieci, `allowBackup=false`.
- Rdzeń w Rust, bez zewnętrznych zależności (kompiluje się offline, mały .so).
- Globalny **budżet RAM**: nie da się uruchomić VM-ów ponad połowę RAM telefonu (wstrzymane VM-y nadal zajmują pamięć i są liczone).
- **Limit dysku na VM** i wybór renderera (Auto / Vulkan / GLES) oraz limit FPS per VM, już w konfiguracji.
- Profil izolacji per aplikacja: ukryj kontakty, SMS, ID urządzenia, blokuj sieć.
- Wersje gościa: Android 7, 9, 11. Języki: polski i angielski (dodaj kolejne w `res/values-xx/`).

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

Wrzuć cały folder na GitHub. Plik `.github/workflows/build-apk.yml` zbuduje APK w chmurze: zakładka Actions, uruchom "build-apk", po zakończeniu pobierz artefakt `free-master-debug-apk`.

Wersje w Gradle (AGP 8.7.3, Kotlin 2.0.21, Gradle 8.9, Compose BOM 2024.09.00, JNA 5.14.0) nie były testowane. Jeśli Gradle zgłosi problem, podbij je do aktualnych. APK zainstaluje się i pokaże panel, ale przycisk "Uruchom" da błąd, bo silnika gościa nadal nie ma.

## Struktura

```
core/src/config.rs    konfiguracja VM i walidacja
core/src/manager.rs   maszyna stanów, budżet RAM, aplikacje, zapis/odczyt, GuestEngine
core/src/ffi.rs       C ABI (wołane z Kotlina przez JNA)
core/src/json.rs      mały zapis JSON dla UI
android/              aplikacja Compose
```

## Co dalej (kolejność ma sens)

1. Wybrać podejście do silnika: (a) klonowanie na poziomie aplikacji (hooki, jak VirtualApp), (b) Android Virtualization Framework (tylko nowsze telefony), (c) pełny własny kontener. To decyzja, która wyznacza resztę projektu.
2. Zaimplementować `GuestEngine` dla wybranego podejścia i testować na prawdziwych telefonach.
3. Dopiero potem rendering, wirtualne kamery, GPS itd.
