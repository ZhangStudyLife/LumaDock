# Luma Dock

Luma Dock 是带透明顶部栏的原生桌面 Dock。界面和动效沿用原版 React、CSS 和 Liquid Glass WebGL 2 实现。本仓库以 [807454213/LumaDock v0.13.5](https://github.com/807454213/LumaDock/tree/v0.13.5) 为基线独立开发，保留原始提交、作者和许可。

**当前为 Rust 移植开发版。** 正式发行前需要通过功能对照、性能和回退验收。构建中的 1.0.0 是候选版本号。测试包在 [Native CI](https://github.com/ZhangStudyLife/LumaDock/actions/workflows/ci.yml) 的成功构建下，正式版以[本仓库 Releases](https://github.com/ZhangStudyLife/LumaDock/releases) 为准。

## Alpha 4 GPU 试用版

在开发分支构建时使用 `cargo build --locked --release --features native-gpu`。Windows 版使用 WGL，Ubuntu X11 版使用 EGL，Linux 开发环境另需 `libegl-dev libgl-dev`。仓库同时保留默认的 Alpha 3 WebView 实现供外观对照。

原生版通过短时图形进程执行移植的 Liquid Glass 卡片和控件 GLSL，生成预乘透明纹理。显卡不支持所需的 OpenGL 版本时使用预先生成的纹理。Windows 由 GDI+ 和分层窗口完成后续合成，Linux 使用 Cairo 与 XRender。常驻进程不会创建网页视图。玻璃材质复用了原有着色计算，面板布局及动画改为 Rust 实现，未完成逐像素对照。光照贴图在启动时生成，动态折射及网页控件行为有差异。冷启动资源应单独统计。

Windows 内部测试使用 `tools/measure-native.ps1`，传入 `-Binary`、`-SHA256`、`-Seconds 600 -Rounds 3`。每轮使用独立配置目录和隐藏渲染表面。只调用程序内部的按钮命中和绘制逻辑，不占用桌面工作区，不注册托盘或系统快捷键。它不能验证真实桌面的窗口切换、合成器延迟和外部输入。测试结果不得替代正式发布的同机对照和功能验收。

## 默认版安装和迁移

| 平台 | 包 | 使用方式 |
| --- | --- | --- |
| Windows 10 1809 及以上，x86 | `LumaDock-<版本>-win-x86.zip` | 解压后运行 LumaDock.exe |
| Windows 10 1809 及以上、Windows 11，x64 | `LumaDock-<版本>-win-x64.zip` | 解压后运行 LumaDock.exe |
| Ubuntu 22.04 / 24.04，amd64 X11 | `lumadock_<版本>_amd64.deb` | 在下载目录运行 `sudo apt install ./lumadock_<版本>_amd64.deb` |

Windows 需要已安装 Microsoft Edge WebView2 Runtime，Ubuntu 需要 WebKitGTK 4.1。应用随包提供本地前端。需要可用的 WebGL 2 才能显示原版的完整玻璃材质。

Windows 第一次切换时，先退出原版，解压到新的可写目录。原版更新器绑定了上游仓库和 Electron 文件结构。建议保留原版目录以便回退。

Windows 读取 `%APPDATA%\Luma Dock\dock.json`，Ubuntu 读取 `$XDG_CONFIG_HOME/luma-dock/dock.json`，默认位于 `~/.config/luma-dock/`。首次读取已有配置会在同一目录备份 `dock.pre-native.json`。两个 Windows 版本共用配置，请避免同时运行。

## 操作

- 从底部 Dock 的设置图标进入偏好设置。支持左侧、底部和右侧停靠。拖动已固定的图标可重排，拖入应用或文件夹可固定。右键固定图标可移除入口。
- 点击已有一个窗口的应用可切换或最小化，多窗口应用可从标题列表选择。悬停显示预览。右键托盘或打开顶部栏菜单可退出。
- 在顶部栏拖动项目，开启或关闭拖动吸附。可调整透明度、图标、时间格式、百分比与媒体显示。常用文件夹快捷键默认为 Ctrl+Alt+E。
- 从控制中心切换设备，滚动亮度和音量图标可按 2% 调节。权限和设备能力取决于本机硬件、驱动、系统服务和桌面环境。Ubuntu 需要 X11 合成器、D-Bus 会话及 deb 推荐依赖。
- “位置与行为”页支持手动检查和下载取消。自动提醒在启动 15 秒后检查，之后每 6 小时检查一次，失败后 30 分钟重试。只有用户确认后才安装。Ubuntu 需要系统授权，安装前须取得上一版可校验的 deb。

## 编译与验证

Rust 负责窗口管理、系统功能和版本更新。Windows 使用 Win32、DirectComposition、DWM 和 WebView2，Linux 使用 X11、WebKitGTK 和 D-Bus。构建时用 Node.js 24 打包原版前端，JS、CSS、着色器和许可随可执行文件分发。运行时无需安装 Node.js 或 Electron。WebView2 会创建基于 Chromium 的子进程，旧版纯原生候选的性能数据不适用于这个版本。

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
