#!/bin/sh
set -eu

echo "[iptv-hub] Stopping and removing luci-app-iptv-hub..."

/etc/init.d/iptv_hub stop >/dev/null 2>&1 || true
/etc/init.d/iptv_hub disable >/dev/null 2>&1 || true

rm -f \
	/usr/bin/iptv-hub \
	/etc/init.d/iptv_hub \
	/etc/uci-defaults/99-iptv_hub \
	/usr/libexec/rpcd/luci.iptv_hub \
	/usr/share/luci/menu.d/luci-app-iptv-hub.json \
	/usr/share/rpcd/acl.d/luci-app-iptv-hub.json

rm -rf \
	/www/luci-static/resources/view/iptv_hub \
	/tmp/iptv-hub \
	/tmp/luci-indexcache* \
	/tmp/luci-modulecache/

/etc/init.d/rpcd restart >/dev/null 2>&1 || true

echo "[iptv-hub] Uninstalled cleanly (UCI config /etc/config/iptv_hub preserved; delete manually if desired)."
