# muse-desktop

用 Tauri 2 + WebKitGTK 把 muse.ai 包装成独立的 Linux 桌面窗口。

## 启动

```bash
./run.sh
```

环境变量：
- `MUSE_PROXY`：代理 URL，默认 `socks5://127.0.0.1:7897`
- `MUSE_URL`：起始 URL，默认 `https://muse.ai/`

## 目录结构

```
run.sh                     启动脚本（单实例、dconf 隔离、音频禁用）
src-tauri/
  Cargo.toml / Cargo.lock  Rust 依赖与锁文件
  tauri.conf.json          Tauri 配置
  build.rs                 tauri-build 构建脚本
  src/
    main.rs          入口，装配 Tauri Builder
    config.rs        环境变量配置
    window.rs        窗口创建、代理注入、导航回调装配
    navigation.rs    站内/外链判定，外链交系统浏览器
    patch_js.rs      注入页面的 JS 补丁
  icons/              窗口与打包图标
  gen/schemas/        Tauri 自动生成的配置 schema
  target/             cargo 构建产物
```

## 关键修复

1. **View Transitions 闪退**：WebKitGTK 2.50.4 的 `document.startViewTransition` 有空指针 bug，`patch_js.rs` 用同步 shim 替换。
2. **视频管道死锁**：muse.ai 时间线并发预加载 MP4 会让 GStreamer 多路管道卡在 `futex_wait_queue`。`patch_js.rs` 采用视口驱动：只加载进入视口的视频，最多 1 路活跃，离开即释放，保留用户点播。
3. **外链拦截**：`navigation.rs` 判定站内/外链，外链交给 `xdg-open`，避免 WebKit 新建 WebView 引发崩溃。
4. **dconf 隔离**：`run.sh` 用 `DCONF_PROFILE=muse` 读 `~/.config/dconf/muse`（空用户库），避免 WebKitGTK 同时读到系统 manual 代理与代码注入代理而冲突。
5. **音频探测**：`run.sh` 设 `ALSOFT_DRIVERS=null` 并降权 GStreamer 音频 sink，消除 OpenAL/JACK 无限重连刷日志。
6. **应用图标**：`icons/muse-round.png`（蓝色渐变 M、白底圆角 RGBA），由源图 `muse-logo.svg` 生成；`muse-desktop.desktop` 的 `Icon=` 指向它，`tauri.conf.json` 的 `bundle.icon` 使用同内容的 `icons/icon.png`。
7. **Stripe 弹窗**：`patch_js.rs` 的 `window.open` shim 只放行站内域名，忽略 Stripe 等第三方脚本的技术 URL，避免被导航拦截交给 `xdg-open` 弹出浏览器。
8. **HTML 预览降级**：WebKitGTK 2.50.4 缺少 Navigation API，muse.ai 的 HTML 预览壳会报 `navigation_guard_unavailable` 并显示「此浏览器不支持 HTML 预览」。`patch_js.rs` 的 `NAV_SHIM_JS` 提供最小 `window.navigation`，并通过 `initialization_script_for_all_frames` 同时注入主页面和预览 iframe。

## 后台调试（不影响主显示）

没有 `cli-muse` 时，可用 Xvfb 虚拟显示运行独立实例；截图只针对 `:99`：

```bash
Xvfb :99 -screen 0 1400x1000x24 -nolisten tcp &
DISPLAY=:99 HOME=/home/czy \
  XDG_DATA_HOME=/tmp/muse-bg-data XDG_CONFIG_HOME=/tmp/muse-bg-config XDG_CACHE_HOME=/tmp/muse-bg-cache \
  MUSE_URL=https://muse.ai/feed ./src-tauri/target/debug/muse-desktop &
DISPLAY=:99 xwd -root -silent | ffmpeg -i - /tmp/muse-bg.png
```

调试完成后关闭该实例和 Xvfb，避免占用资源。

## 构建

```bash
cd src-tauri && cargo build
```

## 已知限制

- WebKitGTK 2.50.4 的 bug 只能绕过，无法根治。升级到 2.52 需 Ubuntu 24.04 环境；实测在隔离环境中 WebView 渲染失效（白屏），故保留当前方案。
- 同一时刻只播放 1 路视频；改 `patch_js.rs` 中的 `MAX_ACTIVE` 可调整。
