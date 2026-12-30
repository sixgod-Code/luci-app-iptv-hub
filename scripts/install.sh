#!/bin/sh
# Universal installer for luci-app-iptv-hub (ImmortalWrt apk & OpenWrt opkg compatible)
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
ROOT_SRC="${SCRIPT_DIR}/../root"
REPO="${IPTV_HUB_REPO:-sixgod-Code/luci-app-iptv-hub}"
VERSION="${IPTV_HUB_VERSION:-latest}"
LOCAL_BIN="${1:-}"

if [ ! -d "$ROOT_SRC" ]; then
	echo "ERROR: root/ directory not found at ${ROOT_SRC}" >&2
	exit 1
fi

detect_target() {
	arch=$(uname -m)
	case "$arch" in
		aarch64|arm64) echo "aarch64-unknown-linux-musl" ;;
		x86_64|amd64)  echo "x86_64-unknown-linux-musl" ;;
		*)
			echo "ERROR: Unsupported architecture: ${arch}" >&2
			exit 1
			;;
	esac
}

echo "[iptv-hub] Installing LuCI2 plugin & procd service files..."

for rel in \
	etc/init.d/iptv_hub \
	etc/uci-defaults/99-iptv_hub \
	usr/libexec/rpcd/luci.iptv_hub \
	usr/share/luci/menu.d/luci-app-iptv-hub.json \
	usr/share/rpcd/acl.d/luci-app-iptv-hub.json \
	www/luci-static/resources/view/iptv_hub/overview.js \
	www/luci-static/resources/view/iptv_hub/settings.js
do
	src="${ROOT_SRC}/${rel}"
	dst="/${rel}"
	mkdir -p "$(dirname "$dst")"
	tr -d '\r' < "$src" > "$dst"
done

if [ ! -f /etc/config/iptv_hub ]; then
	mkdir -p /etc/config
	tr -d '\r' < "${ROOT_SRC}/etc/config/iptv_hub" > /etc/config/iptv_hub
	echo "[iptv-hub] Created default /etc/config/iptv_hub"
else
	echo "[iptv-hub] Preserved existing /etc/config/iptv_hub"
fi

# Stop existing service before replacing binary
/etc/init.d/iptv_hub stop >/dev/null 2>&1 || true

if [ -n "$LOCAL_BIN" ] && [ -f "$LOCAL_BIN" ]; then
	echo "[iptv-hub] Installing local binary from ${LOCAL_BIN}..."
	cp "$LOCAL_BIN" /usr/bin/iptv-hub
elif [ -f "${SCRIPT_DIR}/../iptv-hub" ]; then
	echo "[iptv-hub] Installing bundled binary..."
	cp "${SCRIPT_DIR}/../iptv-hub" /usr/bin/iptv-hub
else
	target=$(detect_target)
	if [ "$VERSION" = "latest" ]; then
		dl_url="https://github.com/${REPO}/releases/latest/download/iptv-hub-${target}"
	else
		dl_url="https://github.com/${REPO}/releases/download/${VERSION}/iptv-hub-${target}"
	fi
	echo "[iptv-hub] Downloading binary: ${dl_url}"
	curl -fL --connect-timeout 10 --max-time 120 "$dl_url" -o /usr/bin/iptv-hub.tmp
	mv /usr/bin/iptv-hub.tmp /usr/bin/iptv-hub
fi

chmod 0755 \
	/usr/bin/iptv-hub \
	/etc/init.d/iptv_hub \
	/etc/uci-defaults/99-iptv_hub \
	/usr/libexec/rpcd/luci.iptv_hub

chmod 0644 \
	/etc/config/iptv_hub \
	/usr/share/luci/menu.d/luci-app-iptv-hub.json \
	/usr/share/rpcd/acl.d/luci-app-iptv-hub.json \
	/www/luci-static/resources/view/iptv_hub/*.js

if [ -f /etc/sysupgrade.conf ]; then
	for p in /etc/config/iptv_hub /usr/bin/iptv-hub; do
		grep -Fqx "$p" /etc/sysupgrade.conf 2>/dev/null || printf '%s\n' "$p" >> /etc/sysupgrade.conf
	done
fi

sh /etc/uci-defaults/99-iptv_hub
/etc/init.d/rpcd restart >/dev/null 2>&1 || true
rm -rf /tmp/luci-indexcache* /tmp/luci-modulecache/ 2>/dev/null || true
/etc/init.d/iptv_hub restart >/dev/null 2>&1 || true

echo "[iptv-hub] Installation complete! Open LuCI -> 服务 -> IPTV 聚合代理"
