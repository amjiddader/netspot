# NetSpot

Share your phone's internet over Wi-Fi, and use it on a Linux computer in every app (browsers, `curl`, `ssh`, `apt`) with no proxy settings.

- **Android** shares the connection (hotspot plus a WireGuard / SOCKS5 / HTTP engine written in Rust).
- **Linux** joins the hotspot and routes the whole computer through a tunnel.
- Windows comes later. Design in `plan.md`, screens in `UI.md`.

Free and open source, by [Wansaw](https://wansaw.com).

## Release on GitHub

Actions tab > **Build all and release** > Run workflow > enter the version (for example `1.2.0`). It builds the APK and the
DEB and the Windows installer with that version, then publishes the release `v1.2.0` with the three files. The version
appears in the Android app info, the app's Settings screen, the helper service, the `.deb` package and the installer.
`Build APK`, `Build DEB` and `Build Windows EXE` can also be run alone.

The Windows installer (`NetSpot-Setup-<version>.exe`) asks for administrator rights, installs to `C:\Program Files\NetSpot`,
and registers the `NetSpotHelper` service. It is unsigned, so Windows SmartScreen shows a warning the first time
(More info > Run anyway). Windows is built only by the workflow, not by a local script.

## Build the Android APK

Needs: JDK 17, Android SDK with platform 37 and NDK (Android Studio: SDK Manager), Rust with `cargo`.

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
./gradlew :androidApp:assembleRelease                       # version from gradle.properties
./gradlew -Pnetspot.versionName=1.2.0 :androidApp:assembleRelease   # or pick one
```

Result: `androidApp/build/outputs/apk/release/androidApp-release.apk` (one universal APK, arm64, armv7 and x86_64).
The first build compiles the Rust engine for three CPUs, so it takes a few minutes.

The APK is signed with `androidApp/netspot.jks` (alias `netspot`, password `netspot123`). The key is public on purpose,
so anyone can build an identical, installable app. Install over a previous build works because the key never changes.

## Build the Linux .deb

Needs: JDK 17, Rust with `cargo`, `dpkg-deb`, `fakeroot`.

```bash
./build-deb.sh            # version from gradle.properties
./build-deb.sh 1.2.0      # or pick one
```

Result: `build/netspot_1.0.0_amd64.deb`. Install and start:

```bash
sudo apt install ./build/netspot_1.0.0_amd64.deb
netspot            # or open NetSpot from the application menu
```

The package installs `netspot-helper`, a small root service (`systemctl status netspot-helper`) that joins Wi-Fi,
creates the tunnel and sets routes and DNS. The app itself never runs as root. Needs NetworkManager and systemd-resolved
(the Ubuntu defaults).

## Use it

1. Phone: open NetSpot, pick a **Hotspot Type** and tap **START HOTSPOT**. `Custom name and password` needs Android 16 QPR1 or newer.
   `Wi-Fi Direct` works on Android 10 and newer with your own password (the name starts with `DIRECT-NS-`).
   `Android picks name and password` works everywhere. Types your phone cannot do are grayed out. NetSpot shows the final
   name and password with a QR code.
2. Computer: open NetSpot, pick the phone's network, enter the password, tap **CONNECT & OPTIMIZE**.

## Layout

```
core/         Rust: netspot-core (host engine), netspot-helper (Linux root service), netspot-proto (shared protocol)
shared/       Kotlin Multiplatform: all screens (Compose)
androidApp/   Android app, hotspot, foreground service, JNI to the Rust engine
desktopApp/   Linux desktop app (talks to netspot-helper over /run/netspot/helper.sock)
packaging/    Debian service file, desktop entry, polkit rule, maintainer scripts
```

Development: `cargo check --workspace` in `core/`. Run the desktop app without installing: `./gradlew :desktopApp:run`
(it needs the helper service from the `.deb` for scanning and connecting).

## Licenses

The NAT router in `core/netspot-core/src/nat/` is adapted from [libwgslirpy](https://github.com/vi/wgslirpy) (MIT or Apache-2.0).
