# NetSpot

Share your phone's internet over Wi-Fi, and use it on a Linux computer in every app (browsers, `curl`, `ssh`, `apt`) with no proxy settings.

- **Android** shares the connection (hotspot plus a WireGuard / SOCKS5 / HTTP engine written in Rust).
- **Linux** joins the hotspot and routes the whole computer through a tunnel.
- Windows comes later. Design in `plan.md`, screens in `UI.md`.

Free and open source, by [Wansaw](https://wansaw.com).

## Build the Android APK

Needs: JDK 17, Android SDK with platform 37 and NDK (Android Studio: SDK Manager), Rust with `cargo`.

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
./gradlew :androidApp:assembleRelease
```

Result: `androidApp/build/outputs/apk/release/androidApp-release.apk` (one universal APK, arm64, armv7 and x86_64).
The first build compiles the Rust engine for three CPUs, so it takes a few minutes.

The APK is signed with `androidApp/netspot.jks` (alias `netspot`, password `netspot123`). The key is public on purpose,
so anyone can build an identical, installable app. Install over a previous build works because the key never changes.

## Build the Linux .deb

Needs: JDK 17, Rust with `cargo`, `dpkg-deb`, `fakeroot`.

```bash
./build-deb.sh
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

1. Phone: open NetSpot, tap **START HOTSPOT**. Android 16 QPR1 and newer let you choose the name and an open network.
   Older versions pick a name and password; NetSpot shows them with a QR code.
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
