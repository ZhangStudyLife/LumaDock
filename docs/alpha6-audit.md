# Alpha 6 回归审计

基准为 807454213/LumaDock 的 3520caddaf2f958fad52d388becba942b7446d67，开发前 git ls-remote 的 main、v0.13.5 和 GitHub latest 均一致。对照为 14de273c09a88f6a3e0b73f342da7dc5b8931a53。下述“复用”表示 Windows x64 从基准提取实现，仅用 windows 目录同名文件覆盖。不能据此推断系统操作或像素验收通过。

|功能|基准文件|Alpha 5 实际路径和问题|Alpha 6 处理及验证边界|
|---|---|---|---|
|启动、单实例、托盘、启动项迁移、热键、配置|main.cjs、startup.cjs、folder-shortcuts.json|main.rs、win.rs、config.rs、win_devices.rs 使用不同的启动和迁移实现|复用原版，启动项仅模拟测试|
|Dock 固定、运行、拖动、分组、预览、切换、最小化、恢复|src/main.jsx、main.cjs、native/WindowHost.cs|ui.rs 的 frames 和 pointer、win.rs，仅通过窗口切换和缩略图接口不能等同原动画|复用原组件和窗口宿主，真实切换及多窗口未验|
|三方向、自动隐藏、缩放、点击回弹、预览离开|src/main.jsx、base.css、icon-click.js|手写 zoom 和点击关键帧，备用 React 也改了 110ms 离开逻辑|恢复固定版本文件，动态交互未验|
|应用发现、Store、快捷方式、文件夹、图标、DPI|catalog.cjs、default-pins.cjs、main.cjs、src/icons、FolderPanel.jsx|win_icon.rs 解析清单，win_devices.rs 扫描开始菜单，手写样式|复用原宿主和图标包，Store 和多 DPI 实机未验|
|顶部栏布局、百分比、时间、自由位置、排序、当前应用、全屏隐藏、工作区|Finder.jsx、useBarDrag.js、useFreeBarPositions.js、BarSettings.jsx、workspace.cjs、BarSpace.cs|ui.rs bar 和 move_bar，win.rs AppBar，非原 DOM|复用，未操作实体工作区|
|液态玻璃|components/liquid-glass 下 engine、dom-snapshot、glass-layer/card/button、controls 的 RangeSlider、Switch、glass 下 runtime、physics、draw、refractionMap、tokens|glass.rs 启动子进程读回固定图，painter.rs 缩放及 GDI+，frost.rs 额外 HWND。没有同一套实时纹理、按压、速度、物理演进|恢复整个 React/WebGL 组件树。哈希不能代替动态验收|
|控制中心、常亮、截图、计算器、桌面、热点|ControlCenter.jsx、devices.cjs、hotspot.cjs、Controls.cs、Hotspot.cs|ui.rs native_controls 与原布局、禁用条件不同|复用，未修改系统|
|Wi-Fi、蓝牙扫描、配对、连接、错误|Connections.jsx、connections.cjs、Wifi.cs、Bluetooth.cs|web_action 和手绘列表使用不同命令结构|复用，假设备测试，未真实连接|
|亮度设备发现、读写、滚轮、回读、热插拔|Displays.cs、hardware.cjs、Hardware.jsx、hardware.css|backlight.rs 无 DDC 高级读数便跳过，内屏只匹配首屏，临时编号，ui/web.rs 用缓存差值；ui/brightness.rs 手绘|恢复 WMI、DDC、VCP、设备 ID 对应和分阶段回读。读写分开验收|
|声音、静音、反馈、默认输出、通信设备、播放检测|Audio.cs、Controls.cs、Hardware.jsx、volume-feedback.js|win_devices.rs 对三种 role 全写，ui.rs 列表未用活动和播放状态|恢复真实设备列表、播放表及通信保护，切换未实测|
|电池、电源计划、模式、阈值|PowerMode.cs、Hardware.jsx|power.rs 与 ui.rs 仅部分入口|复用，电源策略未写|
|媒体来源、封面、进度、跳转、多会话、前后曲|MediaPlayer.jsx、MediaTimeline.jsx、media.cjs、Media.cs|win_devices.rs、ui.rs 的状态和封面路径有差异|按原版当前系统会话处理，未实测跨会话切换|
|公历、农历、节日、历史、七日、城市、缓存|CalendarPanel.jsx、weather.cjs、clock.mjs|service.rs 和 ui.rs 另行实现|复用，日期和天气逻辑单测，在线服务未全验|
|设置各页、主题、图标包、恢复默认|Settings.jsx、BarSettings.jsx、settings.css、bar-settings.css|ui.rs 固定坐标按钮，偏好页和选项状态不同|恢复 React 页面，未逐项改写偏好|
|更新、下载、取消、SHA256、重启和失败回滚|updates.cjs、installer.cjs、Updater.cs|Rust update.rs 针对独立便携包，格式与 Electron 不可互换|独立源，按架构校验。端到端回滚未验|

已确认的额外问题包括 ui.rs 在任意释放后重设 anchor，panels.rs 在首次 present 同时预热两个面板，旧 bench 使用不可见窗口、无真实桌面合成、只测进程一代以及 release.py 使用过期的比例预算。潜在风险包括切换默认输出中途失败、镜像屏重名、拖动中途收到旧值、热插拔失联、面板关闭后异步回调、非整数缩放及负坐标。不得将上述项目当作已验收。

验证分级依次记录编译、单测、模拟设备、真实渲染、真实读取、实际写入、视觉一致、完整场景性能。低层通过不自动证明更高层。原版测试来源为 scripts 下 clock、weather、power、devices、installer、updates、startup、hotspot、test-hardware 和 test-connections。禁用任何桌面、浏览器自动化，原 smoke 不作为运行验收。
