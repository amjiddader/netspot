#!/usr/bin/env bash
# Usage: ./build-deb.sh [version]      (default: netspot.versionName from gradle.properties)
# Builds build/netspot_<version>_amd64.deb : the Compose desktop app, the Rust helper and the systemd service.
# Needs: JDK 17, Rust (cargo), dpkg-deb, fakeroot. No internet access is needed beyond the first Gradle/Cargo download.
set -euo pipefail
cd "$(dirname "$0")"

VERSION=${1:-$(grep '^netspot.versionName=' gradle.properties | cut -d= -f2)}
VERSION=${VERSION#v}
[[ "$VERSION" =~ ^[0-9]+\.[0-9]{1,3}\.[0-9]{1,3}$ ]] || { echo "version must look like 1.2.3 (got '$VERSION')" >&2; exit 1; }
ARCH=amd64
STAGE=build/deb/stage
OUT=build/netspot_${VERSION}_${ARCH}.deb

echo "==> Rust helper"
(cd core && NETSPOT_VERSION="$VERSION" cargo build --release -p netspot-helper)

echo "==> Desktop app image"
./gradlew --no-daemon -q -Pnetspot.versionName="$VERSION" :desktopApp:createDistributable

APP=desktopApp/build/compose/binaries/main/app/netspot
[ -x "$APP/bin/netspot" ] || { echo "app image not found at $APP" >&2; exit 1; }

echo "==> Assembling package"
rm -rf build/deb && mkdir -p "$STAGE"/{DEBIAN,opt/netspot,lib/systemd/system,usr/share/applications,usr/share/icons/hicolor/256x256/apps,usr/share/polkit-1/rules.d,usr/bin}
cp -a "$APP"/. "$STAGE/opt/netspot/"
install -m 755 core/target/release/netspot-helper "$STAGE/opt/netspot/netspot-helper"
install -m 644 packaging/linux/netspot-helper.service "$STAGE/lib/systemd/system/netspot-helper.service"
install -m 644 packaging/linux/netspot.desktop "$STAGE/usr/share/applications/netspot.desktop"
install -m 644 packaging/linux/netspot.png "$STAGE/usr/share/icons/hicolor/256x256/apps/netspot.png"
install -m 644 packaging/linux/50-netspot.rules "$STAGE/usr/share/polkit-1/rules.d/50-netspot.rules"
ln -s /opt/netspot/bin/netspot "$STAGE/usr/bin/netspot"
for f in postinst prerm postrm; do install -m 755 packaging/linux/$f "$STAGE/DEBIAN/$f"; done

SIZE=$(du -sk "$STAGE" | cut -f1)
cat > "$STAGE/DEBIAN/control" <<CONTROL
Package: netspot
Version: ${VERSION}
Section: net
Priority: optional
Architecture: ${ARCH}
Maintainer: Wansaw <https://wansaw.com>
Installed-Size: ${SIZE}
Depends: network-manager, systemd-resolved | systemd, iproute2, policykit-1 | polkitd, libc6 (>= 2.34)
Homepage: https://wansaw.com
Description: Share and use internet over Wi-Fi without any proxy setup
 NetSpot connects this computer to a NetSpot hotspot (a phone sharing its
 internet) and routes every application through it: browsers, curl, ssh,
 apt and the rest. A small background service does the privileged work.
CONTROL

fakeroot dpkg-deb --build -Zxz "$STAGE" "$OUT"
echo "==> $OUT"
dpkg-deb -I "$OUT" | head -12
