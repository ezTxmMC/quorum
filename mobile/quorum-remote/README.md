# Quorum Remote

Android-Companion-App in Rust für **Quorum Desktop**. Spiegelt laufende und bestehende Chats in Echtzeit auf das Smartphone und erlaubt das Senden, Einreihen, Abbrechen und Steuern aller Chat-Parameter (Anbieter, Modell, Bild-Engine, Effort, Geschwindigkeit, Ultracode, Modus, Berechtigungen, Projektordner, Pin/Komprimieren/Löschen).

## Verbindungsarten

1. **Direkt im WLAN (Interne IP + Code-Bestätigung)**
   - In Quorum Desktop unter **Einstellungen → Remote** den Remote-Zugriff aktivieren.
   - In **Quorum Remote** die angezeigte lokale IP-Adresse und den Port (Standard `3847`) eintragen.
   - Entweder den 6-stelligen Kopplungscode vom Desktop eingeben oder direkt auf **Verbinden** tippen und den angezeigten 6-stelligen Bestätigungscode im Popup von Quorum Desktop freigeben.
   - Nach der Freigabe erhält das Gerät ein persistentes Token und verbindet sich automatisch neu.

2. **Relay-Server (über das Internet per Code)**
   - Den Rust-Relay-Server starten:
     ```bash
     cargo run --manifest-path native/quorum-relay/Cargo.toml --release -- --bind 0.0.0.0:8787
     ```
   - In Quorum Desktop unter **Einstellungen → Remote → Relay-Server** die Relay-URL (`wss://…` oder `ws://…:8787`) aktivieren und den erzeugten Code (z. B. `A7K9-M2P4`) ablesen.
   - In **Quorum Remote** den Tab **Relay** öffnen, Relay-URL + Code eingeben und verbinden.

## Architektur

- `rust/`: Rust-Core (`quorum_remote` als `cdylib` + `rlib` + Desktop-Vorschau-Binary `quorum-remote`). Verwaltet WebSocket/TLS (`tokio-tungstenite` + `rustls`/`ring`), Pairing, Reconnect, Profilspeicherung und stellt eine abgesicherte lokale HTTP+SSE-Brücke samt mobiler UI bereit.
- `android/`: Dünner Android-Wrapper (`dev.quorum.remote`) mit `NativeBridge.kt` (JNI) und Edge-to-Edge-`WebView`.
- `scripts/build-android.sh`: Cross-kompiliert `libquorum_remote.so` für `arm64-v8a` und `x86_64` und baut die fertige APK nach `mobile/quorum-remote/dist/Quorum-Remote-android.apk`.

## Lokal bauen

Voraussetzungen: Rust-Targets `aarch64-linux-android` & `x86_64-linux-android`, Android SDK + NDK, JDK 17/21.

```bash
chmod +x mobile/quorum-remote/scripts/build-android.sh
./mobile/quorum-remote/scripts/build-android.sh
```

Desktop-Vorschau ohne Android-Gerät:

```bash
cargo run --manifest-path mobile/quorum-remote/rust/Cargo.toml --bin quorum-remote
```
