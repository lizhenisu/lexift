# GPUI Windows 输入顺序

源码来自 [gpui-pre-windows 0.3.16](https://crates.io/crates/gpui-pre-windows/0.3.16)。其清单记录的 [Zed 源提交](https://github.com/zed-industries/zed/tree/344bcda06a42124147911e689684d48a8853ef6b/crates/gpui_windows) 为 `344bcda06a42124147911e689684d48a8853ef6b`。原始压缩包 SHA256 为 `04e1ede9f667cf0963cd268c308f547e66a23b66f756ef55bf638c097b516504`。保留发行包的 Cargo.toml、src 和 [Apache-2.0 许可](LICENSE-APACHE)，使用工程锁文件。通过 Cargo 覆盖 GPUI Kit 依赖树中的一个既有后端，应用仍只从 GPUI Kit 导入界面 API。

## 修改与原因

只修改 [platform.rs](src/platform.rs) 中 `WindowsPlatformInner::run_foreground_task` 的输入提取条件。前台工作超过 10 毫秒后，原有代码使用 PM_QS_INPUT 连续提取事件。[TranslateMessage](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-translatemessage) 把按键产生的字符消息投递回队列。选择性提取可能让后一个按键先于前面的文字到达输入框。真实窗口中可以复现第一行英文之前出现换行，第二行中英文连在一起。

在每次筛选输入前，使用 [PeekMessageW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-peekmessagew) 的 PM_NOREMOVE 仅检查本线程待处理的 WM_CHAR / WM_DEADCHAR 和 WM_SYSCHAR / WM_SYSDEADCHAR。存在待处理字符即结束这轮提取，沿用原有的唤醒和外层消息循环。不取出或转发检查到的消息，不记录字符，不改变绘制优先级，不在嵌套事件循环里执行其他已投递的任务。

## 维护

升级时先检查上游消息循环。上游有等价顺序保障后去掉覆盖。先在同版 Release 的双屏窗口中对照 `InkCaption -Burst` 与 `InkOrder`，再检验原生输入法组合、菜单快捷键、滚轮、拖动、辅助功能及前台任务堆积下的呈现和退出。参见[标注复验](../../.agents/work/m11-results.md)和[原生脚本](../../scripts/screenshot/README.md)。卸载此补丁时同步更新锁文件、发行审计白名单和第三方声明。
