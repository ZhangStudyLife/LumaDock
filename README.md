# Luma Dock

本分支以 [807454213/LumaDock v0.13.5](https://github.com/807454213/LumaDock/tree/3520caddaf2f958fad52d388becba942b7446d67) 为唯一回归基准。保留原作者、提交历史、MIT、图标和 Liquid Glass 许可。

**Alpha 6 仅用于测试，未通过正式验收。** Windows x64 的界面对照包在 CI 的 fidelity-x64 中。它使用基准版 Electron、React、CSS、WebGL 2 和原版系统模块，覆盖文件在 windows 目录。原版程序与对照程序共用只读测试入口。构建需要完整 Git 历史以提取基准提交。tools/build-fidelity.ps1 在 Windows CI 中构建两份独立的应用资源，并检查发行 CSS 和 GLSL。

Windows x86、对照用的另一份 x64 和 Ubuntu X11 使用 Rust 宿主和相同的 React 源码。Windows 使用 WebView2，Linux 使用 WebKitGTK。D3D11 光学测试只验证独立着色器和输入轨迹。native-gpu 是旧版静态贴图实验，历史版本见 14de273。各方案的性能数据不可混用。

[Alpha 6 审计](docs/alpha6-audit.md) · [验收及发布说明](docs/acceptance.md)

## 默认版安装和迁移

| 平台 | 包 | 使用方式 |
| --- | --- | --- |
| Windows 10 1809 及以上，x86 | `LumaDock-<版本>-win-x86.zip` | 解压后运行 LumaDock.exe |
| Windows 10 1809 及以上、Windows 11，x64 | `LumaDock-<版本>-win-x64.zip` | 解压后运行 LumaDock.exe |
| Ubuntu 22.04 / 24.04，amd64 X11 | `lumadock_<版本>_amd64.deb` | 在下载目录运行 `sudo apt install ./lumadock_<版本>_amd64.deb` |

Windows Rust 测试包需要已安装 Microsoft Edge WebView2 Runtime，Ubuntu 需要 WebKitGTK 4.1。应用随包提供本地前端。需要可用的 WebGL 2 才能显示原版的完整玻璃材质。

Windows 第一次切换时，先退出原版，解压到新的可写目录。原版更新器绑定了上游仓库和 Electron 文件结构。建议保留原版目录以便回退。

Windows 读取 `%APPDATA%\Luma Dock\dock.json`，Ubuntu 读取 `$XDG_CONFIG_HOME/luma-dock/dock.json`，默认位于 `~/.config/luma-dock/`。Rust 版首次读取已有配置会在同一目录备份 `dock.pre-native.json`。两个 Windows 版本共用配置，请避免同时运行。

## 操作

- 从底部 Dock 的设置图标进入偏好设置。支持左侧、底部和右侧停靠。拖动已固定的图标可重排，拖入应用或文件夹可固定。右键固定图标可移除入口。
- 点击已有一个窗口的应用可切换或最小化，多窗口应用可从标题列表选择。悬停显示预览。右键托盘或打开顶部栏菜单可退出。
- 在顶部栏拖动项目，开启或关闭拖动吸附。可调整透明度、图标、时间格式、百分比与媒体显示。常用文件夹快捷键默认为 Ctrl+Alt+E。
- 从控制中心切换设备，滚动亮度和音量图标可按 2% 调节。权限和设备能力取决于本机硬件、驱动、系统服务和桌面环境。Ubuntu 需要 X11 合成器、D-Bus 会话及 deb 推荐依赖。
- “位置与行为”页支持手动检查和下载取消。自动提醒在启动 15 秒后检查，之后每 6 小时检查一次，失败后 30 分钟重试。只有用户确认后才安装。Ubuntu 需要系统授权，安装前须取得上一版可校验的 deb。

## 编译与验证

以下命令适用于 Rust 方案。Rust 负责窗口管理、系统功能和版本更新。Windows 使用 Win32、DirectComposition、DWM 和 WebView2，Linux 使用 X11、WebKitGTK 和 D-Bus。构建时用 Node.js 24 打包原版前端，JS、CSS、着色器和许可随可执行文件分发。运行时无需安装 Node.js 或 Electron。WebView2 会创建基于 Chromium 的子进程，旧版纯原生候选的性能数据不适用于这个版本。

CI 以 Rust 1.93.0、MSVC x86/x64 和 Ubuntu 22.04 为构建环境。Windows 需要 MSVC 桌面 C++ 工具链及 Windows SDK，x86 构建还需要 NASM。Ubuntu 构建依赖为 `build-essential pkg-config libpango1.0-dev libcairo2-dev libdbus-1-dev libpulse-dev libgdk-pixbuf-2.0-dev libwebkit2gtk-4.1-dev`。

```sh
(cd frontend && npm ci --ignore-scripts && npm test && npm run build)
node tools/check-renderer.mjs
cargo fmt --all --check
cargo test --locked
cargo clippy --locked --all-targets
cargo build --release --locked
python3 -m unittest discover -s tools
```

[验收及发布说明](docs/acceptance.md)列出实际测量方式、发布条件和仍需实机核对的项目。[原版操作说明](docs/usage.md)用于迁移对照。

自有代码采用 [MIT](LICENSE)。保留 [Liquid Glass 许可](LICENSE-liquid-glass) 和 [图标来源及许可](licenses/ICON-SOURCES.md)。天气数据由 Open-Meteo 提供。
