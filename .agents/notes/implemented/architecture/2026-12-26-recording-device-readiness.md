# Agent Note: 录制目标与设备就绪分开确认

Status: implemented

## Problem

[旧版同机对照](../../../work/media-results.md)中，用户一进入工具条就开始录制时，1080p60 的两组“准备至首编码”超过旧版 P95 的 110%。[媒体准备和设备创建并行](2026-12-24-recording-parallel-preparation.md)后，图形驱动初始化仍与采集目标绑定、写入器打开串行。直接提前授权取帧会让等待和倒计时期间的内容进入采集流。

## Decision

保留同一录制操作独享的 [Windows 工作进程](2026-12-24-windows-worker-identity.md)。[配置与回执](../../../../crates/recorder/src/windows/bridge.rs)沿用原有私有管道、单帧共享槽以及指令和回执容量。普通录制使用两个独立回执。

1. 完成身份、配置、区域、物理显示器和[适配器选择](2026-12-24-recording-target-and-device.md)检查后，工作进程启用原有读线程，发送 `CAN_BIND`。媒体格式和有界缓冲准备完成、第一条回执有效，主进程才允许工具条提交开始请求。此时没有创建目标、帧池、会话和订阅。
2. 用户明确开始、倒计时已退役且显示器、场景和贴图仍有效时，[桌面入口](../../../../crates/app/src/desktop/recording/transition.rs)先发起准备，再等待画面呈现和快捷键注册。主进程检查音源和排除窗口，按需发送一次 `BIND`，同时打开写入器。[指令读取线程](../../../../crates/recorder/src/windows/bridge/opening.rs)验证首次授权、物理坐标与来源，只把[可跨线程使用的采集目标](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscaptureitem)交给同一进程的设备线程。两个线程分别进入[多线程单元](https://learn.microsoft.com/en-us/windows/win32/com/multithreaded-apartments)。工厂在创建处释放。设备、上下文、帧池和订阅保持单线程所有。
   [物理坐标](../../../../crates/recorder/src/windows/capture.rs)的切换按 [SetThreadDpiAwarenessContext](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setthreaddpiawarenesscontext) 的空返回值判断失败。[旧 DPI 上下文](https://learn.microsoft.com/en-us/windows/win32/hidpi/dpi-awareness-context)可能取合法的 `-1`，避免用通用句柄检查丢弃它。退出时按作用域恢复，独立测试线程用 [AreDpiAwarenessContextsEqual](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-aredpiawarenesscontextsequal) 验证嵌套状态和退出后的实际模式。
   桌面入口使用[一次性呈现确认](../../../../crates/recorder/src/service/start.rs)。等待时主进程录制线程不持有服务锁。界面在两次画面回调及合成器刷新后检查窗口归属，快捷键注册返回后再次检查。确认只对本次会话、操作、请求和排除窗口版本有效。放弃确认、取消或关闭会断开唯一发送端，旧确认无法完成新请求。呈现超时、身份变化或失败均不能授权。直接调用后端的独立验证使用已就绪的受控来源，仍需设备就绪及排除窗口检查。
3. 设备、WinRT 桥接和暂存纹理均已建立后，工作进程才发送 `READY`。主进程验时间、取消状态并再次检查排除窗口，才可发送独立的取帧指令。工作进程复核时序、显示器身份、尺寸和目标。重试、恢复和暂停后结束可在设备就绪后直接绑定。末帧另开采集会话。
4. 两次回执共用从发送配置开始的五秒限期。等待用户输入时以消息和一次到期唤醒处理设备错误。取消直接使管道中的旧回执失效。启动失败先释放采集进程和写入器。音频端点不可用时须重新选择，图形设备失败保留已确认的声音设置，直接重试会创建新的工作进程。

## Alternatives considered

**提前打开图形采集。** 等待用户决定期间没有采集许可。目标绑定与首次取帧分别授权，倒计时退出前不启动采集。

**等界面合成完成后才准备目标。** 这种顺序使界面刷新和后端打开目标的等待相加。按明确开始、目标准备、呈现确认和取帧许可分别约束，可以减少重复等待，保留全部窗口所有权、遮挡及隐私检查。

**跨请求保留设备。** 无法保证驱动分配、来源身份和窗口寿命随录制结束一起退役。

**延长准备时间或只记第二段耗时。** 用户会承担额外的等待。保留每片从准备到首编码的总时间，分别统计输入到首编码和停止到可用成品。

## Consequences

工具条允许操作后仍可能遇到设备创建失败。开始前失败退役并恢复截图，开始后失败可在同一工具条重试。只测准备的诊断进程始终等待完整 `READY`，拒绝绑定和取帧。专用[回执故障验证](../../../../scripts/recorder/README.md)仅在合成来源截留真实回复。它能验证消息时序、超时、清理和恢复，不能覆盖物理显卡切换、驱动卡死和真实用户内容。
