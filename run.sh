#!/bin/bash
# Muse Desktop 启动脚本（Rust + Tauri + WebKitGTK）
# 用法: ./run.sh
# 代理可通过 MUSE_PROXY 环境变量覆盖，默认 socks5://127.0.0.1:7897
cd "$(dirname "$0")/src-tauri" || exit 1

DISPLAY=${DISPLAY:-:1}
USER_HOME=${HOME:-/home/czy}

# 单实例：已在运行就把窗口提到前台
PID=$(pgrep -f '/target/release/muse-desktop' | head -1)
if [ -n "$PID" ] && [ "$PID" != "$$" ] && DISPLAY=$DISPLAY xdotool search --name '^Muse$' >/dev/null 2>&1; then
  WID=$(DISPLAY=$DISPLAY xdotool search --name '^Muse$' 2>/dev/null | head -1)
  DISPLAY=$DISPLAY xdotool windowactivate --sync "$WID" 2>/dev/null
  exit 0
fi

# 隔离的 dconf profile 让 Muse 读到空配置（无系统代理）。
# dconf 查找路径是 ~/.config/dconf/<PROFILE>，不是 ~/.config/dconf-<PROFILE>/profile。
mkdir -p "$USER_HOME/.config/dconf"
printf 'user-db:muse-user\n' > "$USER_HOME/.config/dconf/muse"

# 完全干净环境 + 隔离 dconf + 关沙箱
# 音频后端设为 null 并降权 GStreamer 音频 sink，避免 OpenAL/JACK 无限重连刷日志耗 CPU
# 透传输入法(DBus+ibus)相关变量，否则 Chrome/WebKit 里打不了中文
exec setsid env -i \
  DISPLAY="$DISPLAY" HOME="$USER_HOME" USER=czy \
  PATH="/usr/bin:/bin:$USER_HOME/.local/bin" \
  DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=/run/user/1000/bus}" \
  XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/1000}" \
  XAUTHORITY="${XAUTHORITY:-/run/user/1000/gdm/Xauthority}" \
  GTK_IM_MODULE="${GTK_IM_MODULE:-ibus}" \
  QT_IM_MODULE="${QT_IM_MODULE:-ibus}" \
  XMODIFIERS="${XMODIFIERS:-@im=ibus}" \
  LANG="${LANG:-zh_CN.UTF-8}" \
  LANGUAGE="${LANGUAGE:-zh_CN:zh:en_US:en}" \
  XDG_CURRENT_DESKTOP="${XDG_CURRENT_DESKTOP:-ubuntu:GNOME}" \
  XDG_SESSION_TYPE="${XDG_SESSION_TYPE:-x11}" \
  DESKTOP_SESSION="${DESKTOP_SESSION:-ubuntu}" \
  DCONF_PROFILE=muse \
  WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1 \
  ALSOFT_DRIVERS=null \
  GST_PLUGIN_FEATURE_RANK=alsasink:0,jacksink:0,pulsesink:0 \
  ./target/release/muse-desktop >> /tmp/muse-desktop.log 2>&1
