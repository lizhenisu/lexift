# AccessKit Windows 局部补丁

## 来源

本目录取自 crates.io 的 [accesskit_windows 0.35.3](https://crates.io/crates/accesskit_windows/0.35.3)，对应 [AccessKit 提交 6d0a5fef](https://github.com/AccessKit/accesskit/tree/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/adapters/windows)。原包 SHA256 为 `2cf48dbd04039df6029473f97881c7302010896ff48fa1d967422f312f44a12c`。保留其源码、Cargo 清单、README 与版权声明，按同一提交的 [MIT 许可](LICENSE-MIT) 分发。

## 差异和调用约束

UI Automation 客户端会在窗口销毁后继续持有已发布的 COM 提供程序。其他窗口仍在使用时，进程级断开会使其无障碍元素一并失效。

- `src/context.rs` 为每个已激活窗口登记弱引用，在节点移除时交出缓存中的原对象。窗口退役后忽略新操作，最后一个 `Context` 引用释放时只清理本实例的登记。
- `src/adapter.rs` 将移除的对象随 `QueuedEvents` 持有，直到原有事件完成或整批被放弃。退役时不会通过旧节点 ID 重新查找对象。临时事件对象和占位根仍沿用上游的创建路径。
- `src/lib.rs` 导出 `src/retirement.rs` 的公开接口。宿主在创建窗口前用 `set_retirement_handler` 安装一次回调。节点移除后的回调仅向有界队列投递批次。稍后在 UI 线程检查节点 ID 尚未复用，再断开旧提供程序。宿主负责处理队列溢出与关闭。`retirement-stats` 仅在诊断版统计断开次数、失败数和最后的错误码。
- 窗口销毁时宿主在 `WM_DESTROY` 先停止响应新的 `WM_GETOBJECT`，以 `window_providers` 取得该窗口的最终快照。须在原始 HWND 与运行时 ID 仍然可解析时调用 `RetiredProviders::disconnect`，见 [Windows UI Automation Clean Shutdown 示例](https://github.com/microsoft/Windows-classic-samples/blob/main/Samples/UIAutomationCleanShutdown/cpp/UiaCleanShutdownControl/UiaCleanShutdownControl.cpp#L133-L167)。关闭后的异步任务不能安全地复用旧 HWND。调用时避开跨线程同步 `SendMessage`、UIA 回调、应用锁及可变借用，详见 [Microsoft 的 UiaDisconnectProvider 约束](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcoreapi/nf-uiautomationcoreapi-uiadisconnectprovider)。不满足条件时由最后一窗退役后的会话清理兜底。

## 撤回条件

上游具备等效的逐对象清理能力后，移除本地依赖覆盖、宿主专用接线和本目录。先在 Windows Release 下持续持有设置窗口的既有 UIA 元素，反复打开面板、读取和操作控件、关闭面板，验证旧元素失效、设置窗口原元素持续可用，观察 COM 对象和进程私有字节趋势。另测同一窗口的节点移除与 ID 复用、同步消息重入以及最后一窗退出。
