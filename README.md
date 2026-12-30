# luci-app-iptv-hub

专为 **OpenWrt / ImmortalWrt 旁路由（如斐讯 N1 `aarch64`）** 与 **低配老电视（如小米电视 4 Android 6.0）** 打造的极轻量 **Rust IPTV 聚合、自动测活与零拷贝透明代理服务**（原生 LuCI2 JS 界面，完美融入 Argon 主题）。

## 核心特性

- **纯 Rust 静态单二进制（`musl` + `rustls`）**：零 OpenSSL / 系统动态库依赖，二进制体积仅 ~3 MB，常驻内存 ~15–25 MB，缓存全落 `/tmp/iptv-hub/` 零磨损路由器 eMMC。
- **后台定时聚合与真实测活**：支持标准 `#EXTM3U` 与 TVBox/DIYP TXT 源，并发探测真实首包延迟与 `#EXTM3U`/TS 数据包，自动过滤死链与纯 IPv6 源，支持 Fail-Safe 熔断保护。
- **零拷贝透明代理（纯转发不转码）**：自动重写 HLS `.m3u8` 切片与 `#EXT-X-KEY` 为内网明文 HTTP 代理，彻底根治老旧 Android 6.0 电视 HTTPS 证书过期打不开直播源的问题，并支持单频道多备线自动故障转移。
- **双协议对外服务（默认端口 `8088`）**：
  - `GET /api/channels`：专供极简电视端（`sixgod-tv-lite`）秒加载的轻量化 JSON 列表
  - `GET /live.m3u`：标准 M3U 订阅，兼容 PotPlayer / Kodi / 手机播放器 / SixGod TV
  - `GET /stream/{id}`：透明代理视频流
  - `GET /api/health` / `POST /api/refresh`：健康统计与手动触发测活

## 一键安装（ImmortalWrt `apk` / OpenWrt `opkg` 通用）

```sh
cd /tmp
curl -fL https://github.com/sixgod-Code/luci-app-iptv-hub/archive/refs/heads/main.tar.gz -o iptv-hub.tar.gz
tar -xzf iptv-hub.tar.gz
sh luci-app-iptv-hub-main/scripts/install.sh
rm -rf /tmp/iptv-hub.tar.gz /tmp/luci-app-iptv-hub-main
```

安装完成后打开路由器后台 **服务 → IPTV 聚合代理** 即可查看活频道数、内网订阅地址并管理源预设。

## 卸载

```sh
sh scripts/uninstall.sh
```
