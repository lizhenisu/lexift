# Windows 剪贴板适配与验证

## 调用契约

在后台工作线程调用。唤出面板时用 `clipboard::version()` 记录非零序号，随后按该序号调用 `snapshot(expected)`。普通唤出只读。优先获取 PNG，再取枚举顺序中的第一个 DIB / DIBV5，最后读取 Unicode 文本。图片持有一次复制的原始字节。查询宽高不会生成像素，展开预览时再调用 `Image::rgba()` 生成自上而下、连续存放的直通 RGBA8。界面任务仍须检查窗口、会话、来源和请求是否有效。

用户主动请求把剪贴板图片贴出时，使用 `image_for_pin(expected)`。只处理该次请求所绑定的同一版本。原生顺序是注册 PNG（包含 image/png）、DIBV5、DIB、BITMAP。只有候选格式缺失、不可读、无效、不支持或超限时才退到下一种格式。每次只取一个候选并先释放排他锁，随后解码。若需再次获取下一种格式，重验版本、来源进程及敏感标记。任何一项不符即停止。最后的 BITMAP 路径只读私有副本，按 BGRX 取色并设为不透明。该操作不读普通文本、不发送按键、不写剪贴板。带 native-tests 的构建不允许此入口访问真实剪贴板。

只有用户明确请求兼容复制时，才执行以下流程。

1. `backup(expected)` 在剪贴板打开期间核对版本、格式和敏感标记，预先创建所有可转交的独立介质。任一项不受支持、分配或读取失败就中止，保留原剪贴板并提示手动复制。
2. 发送复制请求前重新检查目标和 `backup.verify(expected)`。此模块不发送键盘事件。
3. `copied_version(previous, source_pid)` 要求序号已改变，当前拥有者属于目标进程。序号只比较相等性，一次复制可能使序号变化多次。`copied_text(stamp, source_pid)` 只读取 Unicode，即使选区同时提供图像。读取前后均检查所有者和版本。
4. 已识别临时副本后，即使收到取消或无法读取文字，也应执行 `backup.restore_if_current(stamp, source_pid)`。写入用临时消息窗口。在同一次排他打开内重查 PID、序号，再清空并按原顺序转交数据。他方写入、拥有者消失或版本不明时停止。成功转交的句柄归系统，未转交的内存清零后释放。清空前失败保留令牌。清空后每种失败介质只再尝试一次，仍失败则报告 `RestoreFailed`。Windows 不提供跨格式的原子提交保证。

面板使用 `write_text_if_active(expected, text, owner)` 执行纯文本命令。先在可移动内存中生成带终止符的 UTF-16，保留调用者提供的空白与换行，拒绝内嵌 NUL 和超限输入。获得写锁后按原版本完整备份旧内容，再检查版本、前台窗口及所属进程与线程。任一身份变化都返回 `Changed`。成功时替换为 `CF_UNICODETEXT`，HTML 和 RTF 不随纯文本发布。其他无需绑定前台窗口的调用可以使用 `write_text_if_current(expected, text)`。失败时只在原锁内回退。回退成功仍向调用方报告 `WriteFailed`，无法完整回退则报告 `RestoreFailed`。按返回的新版本继续工作时仍需检查其有效性。

## 兼容性与上限

- 每次打开最多等待约 80 毫秒。此时间仅覆盖争用重试。外部延迟渲染的耗时由系统及提供方决定，宿主需限制并发并丢弃过期结果。
- 文本上限为 2,097,152 个 UTF-16 代码单元，要求终止符与有效 UTF-16。单张图像最长边 32,768 像素，总计最多 4,000 万像素，输入最多 161,048,576 字节。PNG 解码器另限 8 MiB 工作空间，跳过文本和 ICC 元数据，不展开动画。DIB 支持索引、16/24/32 位及有效位域，检查掩码、调色板、行跨度、方向、像素和配置块边界。
- 最多枚举 64 种格式，备份合计上限 192 MiB。支持文本、区域设置、文件列表、PNG、HTML、RTF、DIB、位图和调色板等明确载体。位图与调色板通过独立 GDI 对象复制。专有格式、所有者绘制、无法物化的延迟格式均阻止主动复制。遇到排除监视标记，或历史和云权限标记并非明确允许，拒绝读取或备份正文。
- 可恢复范围限于已完整物化的 Win32 介质。OLE 私有数据、多流对象、元文件、应用自管的 GDI 介质和其他未知格式均会阻止覆盖。恢复保证针对逐项复制的内容、格式及顺序，无法重建旧拥有窗口、历史序号与 OLE `IDataObject` 的对象生命周期。
- [Windows 的序号](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getclipboardsequencenumber)属于窗口站。零值不可作为写入凭据。系统可能[合成额外格式](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enumclipboardformats)。序号与 PID 可以拦截竞争写入，但无法区分同一进程中同时发起的其他复制事件。还需依靠原窗口、焦点和输入变化检查。
- 普通文件、日志和历史均不保存快照。面板集成测试使用显式夹具，禁止以交互式剪贴板作为测试后备来源。

## 自动化入口

从仓库根目录分别运行。测试日志写入 `target/m5/clipboard-<时间戳>/`，隔离工作进程仅输出阶段名。环境拒绝创建新站时，命令以非零状态退出，报告为 `environment-unavailable`。

```powershell
pwsh -NoProfile -File scripts/clipboard/run.ps1 -Mode Controlled
pwsh -NoProfile -File scripts/clipboard/run.ps1 -Mode Preflight
pwsh -NoProfile -File scripts/clipboard/run.ps1 -Mode Isolated
```

| 模式 | 验证范围 | 证据边界 |
| --- | --- | --- |
| Controlled | 独立 PNG 与 DIB 夹具、替代数据源的版本与恢复策略、纯文本写入与部分失败回退、真实 HGLOBAL / GDI 对象及消息窗口、内存中守护协议测试 | 不打开系统剪贴板。替代数据源的结果不计入真实复制验证 |
| Preflight | 用 `CWF_CREATE_ONLY` 创建受限的新窗口站及私有桌面。子进程独立核实名称、非可见站与非输入桌面 | 不调用剪贴板 API。拒绝旧站、交互站和错误桌面 |
| Isolated | 先通过预检，再在新站的验证进程内实测版本、占锁、原生 EDIT 复制粘贴、多格式恢复、竞争写入、敏感及延迟格式 | 不发送系统按键，不切换输入桌面。需要成功的完整阶段记录，不能代替前台应用与真实快捷键验收 |

[窗口站](https://learn.microsoft.com/windows/win32/winstation/window-stations)拥有剪贴板。同一站内新建桌面无法隔离剪贴板。[创建命名窗口站](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createwindowstationw)可能受账户权限限制，系统生成的站名也可能已存在。测试不请求提升权限、不修改账户或系统策略、不接管现有站，且不会回退到用户剪贴板。

## 一次性真实剪贴板验证

`Live` 会短暂替换当前会话的剪贴板。仅在用户明确同意并独占桌面时单独使用。禁止与其他输入、自动化、剪贴板测试并行。使用同一源码构建带 `native-tests` 的 Release 测试副本与守护器。脚本 `scripts/clipboard/run.ps1` 的 `-Mode Live -Binary <测试副本>` 入口先验证程序具有 v2 协议标记且应用夹具已就位。此模式不会由其他模式自动触发。

1. 守护进程先枚举格式和敏感标记，无法完整识别时在读取正文前拒绝。正式 `backup` 必须成功。原始介质、备用副本及用于比对的 [SHA-256](https://learn.microsoft.com/windows/win32/api/bcrypt/nf-bcrypt-bcrypthash) 仅驻留该进程内存。两次采样的版本、拥有窗口、进程、格式顺序、长度、内容与位图信息必须匹配。
2. 守护器先检查真实占锁、多格式与图片恢复、未知格式拦截、不同拥有窗口竞争及三种 Unicode 写入。每轮使用独立标记。窗口、进程、版本和标记同时匹配才允许操作。只有在同一次关闭写锁时发生系统文本格式合成，才会重开并逐项检查该轮完整合成载荷，确认同一拥有者和标记后采纳新版本。
3. 仅测试构建可调用 `authorize_live_for_test`。测试启动器从一次性会话传入私有映射名，同一个守护器一次只接受一个应用。映射中没有原件和样本文字。发布测试样本时加入独立随机标记及 [Windows 监视、历史与云同步排除格式](https://learn.microsoft.com/windows/win32/dataxchg/clipboard-formats#cloud-clipboard-and-clipboard-history-formats)。标准 EDIT 的 `WM_COPY` 由 Windows 自行写入，只能使用指定的无个人信息文本。此路径要求精确的目标 PID、EDIT 或同进程中经核验的根窗口、纯文字格式、内容和新版本。标准 EDIT 写入的合成选区可能进入 Windows 剪贴板历史。
4. `scripts/context/live.ps1` 通过 `Invoke-LivePanel` 调用测试应用。应用工作线程释放写锁后最多等待 2.5 秒。守护进程在真实应用窗口仍存活时核验该轮所有权和内容，再次获取写锁并复核版本与标记，收回样本后才通知工作线程。脚本在应用和 EDIT 退出前核对交接回执，故障时先调用 `Stop-LexiftLiveClipboard`。剪贴板协议禁止传输任意文字或路径。必要的证据只记录受控阶段、数量和结果，位于 `target/m6/clipboard-live-<时间戳>/result.json`。
5. 正常退出、管道关闭、120 秒指令超时和 Rust 栈展开共用恢复逻辑。仅当排他打开后仍能证明是该会话的预期样本时恢复原件。在锁内和关闭重开后分别复核。遇到无法归属的更新立即保留新写入。故障与原件恢复分开报告，绝不自动重跑。若系统重启、断电、强制终止守护进程或底层写入永久失败，内存备份无法提供持久恢复保证。
