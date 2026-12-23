# Agent Note: Windows 窗口显示与图形会话的生命周期

Status: implemented

## Problem

[整项重构计划](../../proposed/architecture/2026-12-14-lexift-next-gpui-kit.md)要求辅助窗口第一次显示时具有正确的任务栏身份，并且关窗后释放资源。GPUI 的 Windows 后端会在应用级保留 D3D 设备与垂直同步线程。只检查视图的析构，无法解释 GPU 计数器中仍在使用的显存。透明窗口还受到组件根节点背景填充的影响。

## Decision

应用的 `surface` 模块以 `show = false` 和 `focus = false` 创建窗口。每个窗口使用一个 GPUI Kit Base Root。透明画布在此实例上覆盖根背景，保留 Kit 的插件和焦点行为，其他窗口不受影响。Windows 适配层在同一 UI 线程短暂借用句柄，先准备原生角色和物理边界，再显示并仅为允许激活的角色请求一次前台。同步定位后通知 GPUI 更新缩放与视口。发生错误时移除窗口。归还前台前校验来源进程、线程、窗口可见性与当前前台。

窗口拥有自己的任务、回调和渲染表面。连续帧至多保留一个正在准备的图像和待替换的当前图像，替换时归还旧图像给框架。调用者用窗口和请求代次阻止过期帧更新。进程级图形会话另行管理。[面板设备选择](2026-12-23-panel-device-selection.md)只影响 Windows 新建渲染器，不改变既有窗口的退役顺序。无窗口时可通过 `request_windowing(Headless)` 卸载图形设备，下一次打开前按需恢复。每次实测将窗口退役数据、常驻空闲数据、图形会话暂停后的数据分开报告。M1 由验证协议显式控制暂停。[后台应用](2026-12-14-entry-settings-transactions.md)在连续 60 秒无窗口时发出一次暂停请求。复用同一个底层计时器，重开时清除空闲起点。到期后按新的起点重新核对。空闲状态继续 5 秒后仅为当前进程向 Windows 提交一次驻留页回收请求，不改变提交的内存分配量。

应用给自己的原生窗口安装一项不引用任何视图的 UIA 清理回调。使用 [AccessKit Windows 的局部补丁](../../../../third_party/accesskit_windows/PATCH.md)取得该 HWND 已发布的提供程序。在 WM_DESTROY 首先禁止重入的 WM_GETOBJECT 请求，检查当前不处于同步跨线程消息中，在窗口和宿主上下文均有效时逐一断开。随后通知 UI Automation 撤销该 HWND 的事件映射，WM_NCDESTROY 时移除回调。窗口保持打开时，已移除的节点在原有事件发出之后按批次投递到容量 128 的队列。应用在 UI 任务中检查 ID 仍未复用，避免断开重新出现的控件。在消息处理之外，[常驻控制器](../../../../crates/app/src/desktop/idle.rs)在 GPUI 窗口连续消失 2 秒后复查窗口集合，平台再次确认受管 HWND 已全部退役且没有同步发送消息，才断开进程级 UIA 连接。重开撤销截止时间，新的空闲段复用仍在等待的单个计时器。任务只持有截止时间，不保留窗口、视图或原生句柄。正在使用的设置窗口或编辑器继续保留无障碍连接。详见 [UiaReturnRawElementProvider](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcoreapi/nf-uiautomationcoreapi-uiareturnrawelementprovider) 和 [UiaDisconnectAllProviders](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcoreapi/nf-uiautomationcoreapi-uiadisconnectallproviders)。

## Alternatives considered

**显示后再修改样式。** 已显示窗口可能短暂出现在切换器或抢占输入。隐藏创建使原生身份成为显示的前置条件。

**统一修改主题背景实现透明。** 全局的背景变更会同时破坏普通设置和输入页面的表面。实例级覆盖可在同一事件循环中验证不同角色共存。

**为画布另建原生呈现表面。** 当前 GPUI 路径已能呈现指定的半透明像素、笔迹和动态 BGRA 帧。增加第二套渲染生命周期没有实测收益。专业工具在具体输出或帧预算不足时再分区域评估。

**关闭最后一窗立即卸载设备。** 卸载可回收 GPU 资源，但设备重建使紧接着的重开明显变慢。保留明确的暂停与恢复接口，允许后台服务在空闲时机调用。

**每次关窗都取消并重新申请定时任务。** 当前 GPUI Windows 调度器直到到期才释放底层回调。重复开关在一分钟内可留下数百个无用等待。单一截止时间保留一样的用户行为。

**仅在窗口完全销毁后清理提供程序。** 此时 AccessKit 无法解析原始宿主及完整 RuntimeId。实测会使原生断开失败。保留补丁直到上游提供等效能力，升级时复测 [Windows 官方示例](https://github.com/microsoft/Windows-classic-samples/blob/main/Samples/UIAutomationCleanShutdown/cpp/UiaCleanShutdownControl/UiaCleanShutdownControl.cpp#L133-L167)中的销毁顺序和 [UiaDisconnectProvider 的限制](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcoreapi/nf-uiautomationcoreapi-uiadisconnectprovider)。

**每次末窗关闭后立即断开进程连接。** 25 毫秒的延迟会把热重开变成反复销毁和重建同一个进程的 UIA 连接。当前系统的独立观察程序每轮增加约 4 个句柄，窗口局部释放不能补偿客户端的连接抖动。采用 2 秒静置保留快速重开期间的进程连接，单个窗口和控件仍按原时序立即退役。

**在任一窗口销毁时全局断开无障碍连接。** 这可能破坏其他窗口中读屏软件正在使用的引用。仅在所有窗口消失后执行全局清理，单窗销毁时只清理该 HWND 的提供程序和事件映射。

## Consequences

每次升级 GPUI Kit 必须复测隐藏创建、双屏切换、捕获排除前后图像、焦点保护与资源趋势。测试仅覆盖本次 Windows 图形栈。无窗口时的设备内存和短期缓存需要单独解释。GPU 暂停后的冷恢复耗时必须纳入发布测量。使用 [EmptyWorkingSet](https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-emptyworkingset) 的代价是后续页面可能需要重新调入。工作集修剪不能证明设备释放。每次同时报告请求前后的实际工作集、私有字节及 GPU 计数器，并用不含驻留页回收操作的对照测量重建代价。见[验证记录](../../../work/verification.md)。
