# NetSpot: UI Specification

Status: **final for v1**, derived from the reference screenshots `ui1.png` (desktop Settings), `ui2.png` (desktop Connect), `ui3.png` (Android Hotspot) and the logo `logo.png`. Every platform must follow this file. Where this file and `idea.md` differ, this file wins.

## 1. Principles

1. One design, one codebase (Compose Multiplatform). Android and desktop differ only in navigation layout and window chrome.
2. One main action per screen, named by what it does (`START HOTSPOT`, `CONNECT & OPTIMIZE`).
3. Cyan to pink is the brand gradient. Cyan is the primary accent. Pink marks VPN mode (section 3).
4. Show the facts the user needs: SSID, password, port, mode, daemon status.
5. Dark theme only in v1. Dark, slightly blue-green glass surfaces with soft borders.

## 2. Colors

Sampled from the screenshots and `logo.png`.

| Token | Value | Use |
| :-- | :-- | :-- |
| `background` | `#11141B` | App background (logo background) |
| `surface` | `#1C2126` | Cards, sidebar, panels |
| `surfaceRaised` | `#222A30` | Selected list item, inputs, hover |
| `outline` | `#2D3A42` | Card and field borders (1 dp) |
| `textPrimary` | `#F1F5F9` | Titles, values |
| `textSecondary` | `#94A3B8` | Subtitles, hints, inactive nav |
| `accent` | `#19D8F9` | Primary accent: switches, selected nav, focus ring, chips |
| `accentEnd` | `#48B8F6` | End of the primary button gradient |
| `accentSoft` | `#4EE4F0` | Start of the primary button gradient |
| `vpn` | `#FA3796` | VPN mode button and badge (Android: `#F7378E`) |
| `success` | `#40B96B` | Running, Connected, strong signal |
| `error` | `#EF4444` | Errors, blocked |

Brand gradient (logo, loading and hero art only): `#19D8F9` at left to `#FA3796` at right, with a soft glow of the same colors.

Primary button fill: horizontal gradient `accentSoft` to `accentEnd` on desktop. Android uses solid `accent`. Labels are bold caps. Use `background` color for the label unless contrast against the fill is under 4.5 to 1, then use white.

## 3. Mode color

- Everything interactive uses the cyan `accent`.
- **VPN mode** is the only use of pink. It appears as a pill button `VPN MODE` in the desktop title bar (ui2) and as a round pink shield button at the top right on Android (ui3). When VPN mode is on, the pill is filled pink with a glow.
- The VPN feature is not built in v1 (see `plan.md`). The control exists in the layout. Until VPN ships it opens a `Coming soon` sheet. Do not hide it, since it is part of the reference design.
- Settings (ui1) shows a smaller shield toggle in the header. It is the same control as the VPN pill, in compact form.

## 4. Navigation and layout

### Desktop (Linux, Windows)

Window with a custom title bar (app icon, `NetSpot`, VPN pill, minimize, maximize, close). The window is about 1060 x 605 by default and resizable.

Left sidebar, about 200 dp wide, `surface` fill:

- Top: logo circle (about 56 dp, with glow) and the name `NetSpot` in ui1. In ui2 the logo is larger above the nav.
- Nav items with a 20 dp line icon and a label. The selected item has a `surfaceRaised` fill, a 3 dp cyan bar at its left edge and cyan icon and text.
- Order: **Connect, Hotspot, Settings**. The reference Settings screen also lists `VPN` (with a `Coming Soon` chip), `Diagnose` and `Stats`. These three are **not in v1**. Do not build them. Keep the order above.
- Bottom: a small status line, a green dot and `v1.0.0 • Daemon: Running` (red dot and `Daemon: Stopped` when not running). On Settings it reads `Connected:` and the state, for example `Hotspot Active`.
- Default tab: Connect. The Hotspot tab is hidden when the Wi-Fi adapter cannot host.

Content area header (ui1): app icon, `NetSpot` and `v1.0.0` on the left, VPN toggle on the right. Page title (24 sp semi-bold) and a one-line subtitle in `textSecondary` follow.

### Android

- Top bar: small logo, `NetSpot`, pink shield button on the right.
- Bottom bar with three items: **Hotspot, Connect, Settings**, icon above label. Selected item is cyan with a short cyan bar above the icon. Default tab: Hotspot.
- The device frame, status bar and the color palette strip at the bottom of ui3 are part of the mockup, not the app.

## 5. Components

- **Card:** `surface` fill, `outline` border, 12 to 16 dp radius, 16 to 20 dp padding, title 16 sp semi-bold, subtitle 12 sp `textSecondary`, no shadow.
- **Primary button:** pill on Android (fully rounded, centered, about 200 dp wide, cyan fill with glow). On desktop a full-width 48 dp button with 12 dp radius and the cyan gradient. Icon plus caps label on desktop.
- **Secondary button:** `surfaceRaised` fill, `outline` border, 12 sp label (for example `Restart Service`). `Sync Now` is a small cyan-filled button.
- **Field:** `surfaceRaised` fill, `outline` border, 8 to 12 dp radius, small label above (desktop) or inside at the top (Android, with a leading icon), value below. Password fields have an eye toggle. Dropdowns have a chevron and show a provider icon where one exists.
- **Segmented control:** two or three options in one rounded track, selected option filled cyan with dark text. Used for `DNS Mode` (`Encrypted (DoH/DoT)` and `Normal (UDP)`) and Android `Band` (`Auto`, `2.4G`, `5G`).
- **Switch:** cyan when on. A switch row has the label on the left and the switch on the right. A row can show a text such as `Enabled` next to the switch.
- **Checkbox:** square, cyan check when on, label to the right, optional info icon.
- **Chip:** small pill with a `surfaceRaised` fill. Variants: rule count (`34,210 rules`), `NetSpot Verified` (cyan outline, shield icon), `Running` (green dot, green text), status text (`Optimized for Mobile Hotspot Sharing (TTL=65, MTU=1380)`), `Coming Soon`.
- **Signal bars:** four ascending bars. The connected NetSpot network shows green bars. Other networks show gray bars and a lock icon when secured.
- **Spacing:** multiples of 4 dp. Page padding 24 dp desktop, 16 dp Android. Gap between cards 16 dp.
- **Typography:** system sans-serif (Inter-like). Page title 24 sp, card title 16 sp, body 14 sp, caption and chips 12 sp.

## 6. Screens

### 6.1 Connect (desktop, ui2)

Two cards side by side in the content area.

**Left card, `Available Networks`** with a refresh icon at the top right and a scrollable list:

- Each row is a rounded tile with the SSID (bold), signal bars and a lock icon for secured networks.
- The selected tile has a cyan border and glow. It also shows the `NetSpot Verified` chip and `Secure (WPA2)` with a small lock.
- `NetSpot Verified` appears only for a network that answered the NetSpot probe (see `plan.md` section 5).

**Right card, `Connect to <SSID>`** with a Wi-Fi icon:

1. `Password` field with eye toggle (only for secured networks).
2. `DNS Provider` dropdown: Cloudflare (1.1.1.1), Quad9, Google, AdGuard, Custom.
3. `DNS Mode` segmented control: `Encrypted (DoH/DoT)` (default) and `Normal (UDP)`.
4. `Block Ads & Malware` switch row with the text `Enabled`.
5. `Anti-Throttle Options` checkboxes:
   - `Auto TTL 65 & MTU 1380 (Anti-Throttling)` with an info icon, on by default.
   - `Enable IPv6`, off by default.
   - `Auto-Connect to this network`, off by default.
6. Primary button `CONNECT & OPTIMIZE`.

Mode selection (`Auto detect`, `WireGuard`, `Proxy`) is not in the reference. It stays as an `Advanced` row, collapsed, under the checkboxes. A NetSpot Verified network fills host, port and mode automatically.

After connecting, the right card turns into a status card: host, mode, connection time, speeds and a `Disconnect` button in the same position as the primary button.

On Android, Connect uses the same two parts as two steps: the list first, then the card as a bottom sheet.

### 6.2 Hotspot (Android, ui3; desktop when supported)

Top to bottom:

1. **Top:** while idle only a small logo (38 dp). While sharing, an animated icon: the logo pulses inside a turning cyan-to-pink ring with two cyan ripples spreading outward.
2. **Status chip** under the hero: `Ready to Share • 0 Devices Connected`, or `Sharing • N Devices Connected` in green.
3. **Hotspot Type** dropdown above Mode (Android). Three types: `Custom name and password` (Android 16 QPR1 and newer), `Wi-Fi Direct` (Android 10 and newer; name starts with `DIRECT-NS-`, password required) and `Android picks name and password` (every phone). Types the phone cannot do are shown grayed out with the reason and cannot be picked. The choice is remembered, and each type remembers its own name and password. Wi-Fi Direct gets a generated 10-character password the first time, which the user can change.
3. **Mode** dropdown. Default `Auto (WireGuard + SOCKS5 + HTTP)`, which serves WireGuard (UDP) and SOCKS5 and HTTP (TCP) on the one port number. Other options are single protocols. WebSocket was dropped from v1.
4. **Port** field with a `123` icon. Default `4146`.
5. **Network Name (SSID)** field with a phone icon. Example `Galaxy S22 Ultra`. Read-only (placeholder `Chosen by Android`) for the type where Android picks the name. For Wi-Fi Direct a caption shows the full name including the `DIRECT-NS-` prefix.
6. **Password** field with a lock icon. `None` is allowed where the OS supports an open hotspot.
7. **Band** segmented control: `Auto`, `2.4G`, `5G`.
8. Primary pill button `START HOTSPOT`, which becomes `STOP HOTSPOT` while running.
9. While running, the settings card is hidden. The screen shows the animated icon, the status chip, a Share card and the `STOP HOTSPOT` button. The QR code sits on a white rounded box (black modules on pure white, so every scanner reads it); under it are network, password, address, mode, traffic and a `Copy details` action.
10. The Start and Stop button is pinned at the bottom of the screen and never scrolls away.
11. When starting fails because Wi-Fi is busy or off, a red-bordered card explains it and offers `Enable Wi-Fi` (opens the system Wi-Fi panel; Android does not let apps switch Wi-Fi on silently) and `Open hotspot settings` (Android does not let apps switch the mobile hotspot off). The card refreshes by itself once Wi-Fi is on.

Android shows the persistent notification `NetSpot is sharing internet` with a `Stop` action.

### 6.3 Settings (desktop, ui1)

Page title `Settings`, subtitle `Configure hotspot sharing, anti-throttling, and ad-blocking rules`. A two-column grid of cards (one column on Android).

**Left column**

1. **AdBlocker Profiles** (`Block ads, trackers, and malware at the network level`):
   - Switch rows with a rule-count chip on the right: `AdGuard DNS Filter` (on), `OISD Basic` (on), `Malware & Trackers` (off). The reference screenshot says `uBlock Base Filters`. That list is made of page and URL rules and gives only 36 domains a DNS blocker can use, so the AdGuard DNS filter (about 200,000 domains) replaces it.
   - `Custom Gist URL` field with a `Sync Now` button next to it.
   - Caption: `Last synced: Today, 14:22 • Rules compiled: 47,060`.
2. **System Integration** (`Manage background daemon and application behavior`):
   - `Background Service` row with a `Running` chip and a `Restart Service` button.
   - Switch rows: `Launch at Startup`, `Minimize to System Tray`, `Auto-update AdBlock rules`.
   - Chip: `Daemon v1.0.0 (Active, Privileged)`.

**Right column**

3. **Anti-Throttle & Kernel Tuning** (`Bypass carrier rate limits and packet inspection`):
   - Two-by-two grid of fields: `IPv4 TTL` (65), `IPv6 Hop Limit` (65), `Interface MTU` (1380), `Default Bind Port` (4146).
   - Switch `Disable IPv6 on Hotspot Interface`.
   - Status chip `Optimized for Mobile Hotspot Sharing (TTL=65, MTU=1380)`, which updates from the field values.

The About section (version, `wansaw.com`) is not in the reference. It is the last small card; tapping it opens https://github.com/amjiddader/netspot in the browser. DNS defaults live on the Connect screen, so Settings has no DNS card.

## 7. Behavior rules

- **Errors:** inline text under the field when a field is at fault. Otherwise a snackbar with a one-sentence reason and a `Retry` action where possible. No raw exception text.
- **Loading:** progress indicator inside the primary button. The label width stays the same.
- **Permissions (Android):** ask for Wi-Fi and nearby-device permissions when the user first taps `START HOTSPOT`, with one sentence of explanation before the system dialog.
- **Desktop privileges:** the UI never asks for a password. When the daemon is not running, the bottom status line shows `Daemon: Stopped` and Connect shows a card with `Install Service` or `Restart Service`.
- **Settings save:** switches and fields apply immediately. Fields validate on blur (TTL 1 to 255, MTU 576 to 1500, port 1024 to 65535).
- **Accessibility:** touch targets at least 48 dp, text contrast at least 4.5 to 1, every icon-only button has a text description. Signal bars and the lock icon also carry a text description.

## 8. Assets

- `logo.png` (1498 x 1498) is the master icon: a dark disc with three glowing cyan-to-pink orbit ellipses with node dots around a Wi-Fi symbol. Use it for the launcher icon, tray icon, installer, sidebar logo and the hero.
- For the title bar and small sizes (24 dp and below), use a simplified mark: shield outline with the Wi-Fi symbol inside, in the brand gradient. Make it from the logo, because the orbits do not read at that size.
- All other icons are line icons from the Material icon set, 20 dp, 1.5 to 2 dp stroke.

## 9. Changes from the provisional version

- Colors replaced with values sampled from the screenshots. The earlier `accentHost` and `accentClient` split is gone: cyan is the accent and pink is only VPN.
- The header VPN control is kept (it was removed before).
- Desktop nav order is Connect, Hotspot, Settings, as in ui2. Reference items `VPN`, `Diagnose` and `Stats` are out of v1.
- Hotspot gains a `Band` control and a `Mode` dropdown with an `Auto` option. Connect gains the `Anti-Throttle Options` checkboxes and the `DNS Mode` segmented control.
- Settings is restructured to match ui1 (AdBlocker Profiles, System Integration, Anti-Throttle & Kernel Tuning).
