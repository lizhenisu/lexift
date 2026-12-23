# Agent Note: Windows 媒体组件按需加载

Status: implemented

## Problem

Windows 在进入主函数前解析 EXE 的普通导入。发行包审计发现，录屏、预览、导出和录音格式转换共同引入了 `mfplat.dll` 和 `mfreadwrite.dll`。只把录屏对象推迟到首次使用时创建，仍可能使缺少系统媒体组件的机器在托盘出现之前就启动失败。[Windows N 的媒体功能包](https://support.microsoft.com/en-us/windows/experience/platform-variants/media-feature-pack-for-windows-n)属于可选系统组件。用户使用截图、面板或设置时不应先满足录屏的运行条件。

## Decision

[媒体适配层](../../../../crates/media/src/codec/foundation.rs)拥有两份系统模块引用和固定的十个导出函数。首次媒体请求在工作线程进入 COM 多线程单元后，使用 [LoadLibraryExW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryexw) 的 `LOAD_LIBRARY_SEARCH_SYSTEM32` 标志加载固定模块名，再用 [GetProcAddress](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-getprocaddress) 按名称取得各项地址。加载器不接受业务路径、配置值或外部 DLL 名。任一步失败都释放本次引用，不缓存失败。下一次操作可在同一进程重试。

完整绑定成功才发布只读函数表。并发首次请求在初始化期间串行，已完成的调用只读表。成功加载的两个代码模块保留到进程结束，异步组件退役后仍有有效的代码地址。各媒体对象和会话仍按所属窗口或任务退役，遵循[窗口与渲染生命周期](2026-12-14-window-rendering-lifetime.md)。[Runtime](../../../../crates/media/src/codec.rs) 为每个成功的 [MFStartup](https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mfstartup) 配对一次 `MFShutdown`，再退出本线程的 COM 单元。未成功启动时不执行关闭。模块引用不持有播放器、帧、声音设备、文件或回调。

[编码](../../../../crates/media/src/encoder.rs)、[读取](../../../../crates/media/src/reader.rs)、[预览声音](../../../../crates/media/src/sound.rs)、[重编码](../../../../crates/media/src/trim.rs)和[音源转换](../../../../crates/recorder/src/windows/audio_convert.rs)使用同一套绑定。格式、接口与媒体类型仍沿用 Windows SDK 投影。只有导出函数调用使用显式 ABI。录屏准备失败时，宿主[识别错误](../../../../crates/app/src/desktop/recording/notices.rs)，[等待退役后恢复截图](../../../../crates/app/src/desktop/recording/transition.rs)，按当前语言提示检查媒体功能包。缺少组件不触发静默降档、去掉音轨或自动下载。

## Alternatives considered

**保留普通导入，仅把首次编码推迟。** 操作系统先解析依赖，应用尚未取得[后台入口](2026-12-14-entry-settings-transactions.md)的控制权，无法给出缺少媒体组件的恢复提示。

**使用 MSVC 延迟导入。** [默认的延迟加载助手](https://learn.microsoft.com/en-us/cpp/build/reference/understanding-the-helper-function?view=msvc-170)在入口不可用时会进入异常处理路径。仍要为第一次调用做完整预检，并为每个可执行文件保持链接选项一致。固定的十项 ABI 足够集中，显式表可以统一返回可恢复错误。

**每次退役最后一个窗口时卸载 DLL。** 窗口销毁、媒体工作线程完成和系统异步代码停止执行是三个不同的时点。逐次卸载需要证明没有延迟调用再进入这两份代码。接受固定的代码映射成本可以简化所有权，并避免反复加载。

## Consequences

首次录屏承担加载开销。已用过录屏的常驻进程可继续映射这两个模块。测量资源时仍要单列 COM、线程、句柄和缓冲退役。升级 Windows SDK 或 windows-rs 必须复核函数名、参数宽度、调用约定和 COM 引用转移。新增直接调用可能重新引入应用启动依赖，故 [PE 审计](../../../../scripts/distribution/pe.py)须同时检查普通导入与延迟导入。不得把系统 DLL 复制进安装包。

部分加载失败时，每次成功获得的模块引用仍须配对调用 `FreeLibrary`。进程模块名单反映采样时的映射状态，不能单凭它推断直接引用的归属。错误路径另用[独立系统对照](../../../../scripts/recorder/module_reference.py)核对相同 Windows 环境中成功释放后的映射状态，另查应用本身的加载、释放和缓存发布。

[加载器测试](../../../../crates/media/src/codec/foundation/tests.rs)覆盖缺失模块、逐项缺少导出、失败后重试、首次并发和真实媒体工厂。媒体可用时仍需独立解码检查录制、预览、音频与导出。受控失效只说明错误路径可恢复。Windows N 未安装媒体功能包的真实部署与受控测试分列在[验证记录](../../../work/media-results.md)。
