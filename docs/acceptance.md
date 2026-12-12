# 原生版验收与发布

## 验收状态

测试基线为上游 v0.13.5，提交 `3520caddaf2f958fad52d388becba942b7446d67`。发行文件的 SHA-256 为 `ac8545c358108791ce98b4c6f1e543c4c0762f1db08d04b1e197ceb1641dd21d`。

构建检查覆盖三种编译目标、配置迁移、快捷操作的布局、更新元数据、下载取消、校验拒绝和发布条件。Ubuntu CI 还安装 deb、查询版本并卸载。测试数据生成器仅写入单元测试的临时目录。

下列项目仍需人工确认，缺一项时不得标为验收完成。

- 对照 v0.13.5 验证固定、移除、拖动、多窗口选择和预览、自动隐藏、全屏收起、工作区恢复、多显示器和不同 DPI。核对五套图标、透明度、回弹、快捷键、开机自启及已禁用启动项。
- 验证内屏及外接屏的亮度回读、音频路由、音量反馈、无线网络连接、热点、蓝牙配对与音频连接、电源模式和阈值。核对对话框取消、设备不可用及权限拒绝。
- 验证媒体封面、进度、切歌和拖动跳转，核对农历、天气与历史日期。原生界面的玻璃效果、动画、旧版窗口收缩行为和具体桌面兼容性尚未通过原版对照。
- 用两份真实发行包验证升级、损坏包拒绝、取消、授权失败和启动超时回退。Ubuntu 授权回退也需要先前版本可用。首次正式版之前不具备完整的线上升级链。
- 32 位 Windows 10、实际 AMD 和 Intel 桌面、多显示器以及真实外设的结果分开记录。没有实测时在版本说明中明确标记。首版不包含 Wayland。

## 性能记录

对运行中的进程使用 `tools/measure.py`。测量只读取系统计数器，操作由测试人员完成。需要 Python 3 和 psutil。默认每轮预热 120 秒、每秒采样一次、共采样 600 秒，连续三轮。

固定分辨率、缩放、电源模式、程序数量和配置。静置时保持顶部栏和 Dock 可见。混合场景按分钟重复相同顺序的应用切换、悬停预览、面板开关、媒体操作和窗口变化。分别记录动画帧时间、输入延迟、峰值内存和多次开关面板后的内存变化。采样脚本按进程树累加 CPU 用户时间及系统时间，按秒记录私有驻留内存与 RSS。进程快照对采样间隔内启动并退出的进程存在漏计风险。

```sh
python3 tools/release.py source-id
python3 tools/measure.py --desktop PID PLATFORM SCENE REVISION performance/PLATFORM-SCENE.json
python3 tools/release.py check 1.0.0
```

- PLATFORM 使用 `baseline`、`win-x86`、`win-x64`、`ubuntu22`、`ubuntu24`。基线为固定提交，候选用 source-id。禁用本机 WSL。两种场景分别采样静置和真实日常混合使用。
- 三轮 CPU 均值取中位数，严格低于 20 ms/s。私有驻留每轮取 P95 再取中位数，严格低于 50 MiB。等于阈值也失败。基线必须保留，无比例门槛。
- 仅在实际可见完整桌面工作负载下使用 --desktop。计数器还要附进程树、CPU 用户和内核时间、总工作集、Private Bytes、各 GPU 引擎及显存、冷暖启动、长时变化、提交和二进制身份。Windows 的 measure-alpha6.ps1 提供隔离短测，输出 formal=false，不能替代此记录。
- 人工签核 performance/acceptance.json 包括 revision、version 和 functional、smooth、rollback、intel_linux、visual、hardware_writes、latency、gpu_accounted、stability。缺真实证据不得签核。检查不能代替人工复核原始证据。

## 版本发布

每日北京时间 08:17 检查上游正式 Release，新增版本按差异创建 Issue。新功能经过适配及验收后再合入独立仓库的 main。客户端只从 ZhangStudyLife/LumaDock 获取正式更新。

首版为 1.0.0。后续默认递增补丁版本，合并的 PR 带有 `minor` 或 `major` 标签时按相应级别递增。纯文档修改不发版。构建、安装测试和验收全部通过后，工作流复核 main 的提交、计算 SHA256SUMS、准备草稿并发布带版本 Tag 的正式版。已有正式 Tag 的提交不会重复发布。
