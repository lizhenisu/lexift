# Windows 图片另存

[export](src/export/mod.rs) 管理用户选择位置、取消和提交。图片来源、剪贴板版本、编码与成功记录由调用方负责。平台层只接收已编码的内存数据，不读写剪贴板。非 Windows 平台返回 `Unsupported`。

## 一次保存

1. 用户明确选择保存命令时，UI 线程调用 `SaveOwner::capture`。只接受当前前台窗口，记录它的 HWND、进程与线程身份。面板会话保留 `cancellation()`，关闭时调用 `cancel()`。窗口控制器仍须用会话号和请求号过滤迟到的结果。
2. 后台任务复核来源版本，调用 `choose_png(chinese)`。一个进程同时最多持有一个保存对话框，重复请求直接返回 `Unavailable`。独立的 COM STA 线程创建 [IFileSaveDialog](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-ifilesavedialog)，在显示前复核前台和原窗口，指定该窗口作为所有者。线程仅在对话框存续期间工作。原生接口、事件订阅和 COM 初始化均在同一线程释放。
3. 初始文件名为 `Lexift.png`，过滤器和默认扩展名只允许 PNG。使用 [OnFileOk](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifiledialogevents-onfileok) 校验用户输入与解析后的文件名。允许省略扩展名以及大小写混用，拒绝其他格式、尾随点和数据流路径。启用系统覆盖确认，不生成试写文件，不加入最近文档。
4. 用户取消返回 `Ok(None)`。关闭面板时，取消令牌只向仍属原进程和 STA 的对话框及其覆盖提示请求关闭。窗口关闭前已发出取消的场景在原生事件中调用 [IFileDialog::Close](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifiledialog-close)。该模块不会主动激活面板或其他程序。用户切到外部应用后，恢复前台由窗口控制器判断。
5. 用户确认后得到一次性的 `Destination`。后台从已选定的原图生成直通 RGBA PNG，再调用 `write`。平台检查容器头尾，完整编码由图片模块保证。只有写入成功才可关闭面板并登记命令。取消和失败保留查询、选择及预览，重试须重新选择位置。返回值与错误只带状态，不含个人路径或系统错误正文。

系统覆盖确认会再创建一层对话框。在保存窗所属的 STA 通过 [TaskDialogIndirect](https://learn.microsoft.com/en-us/windows/win32/api/commctrl/nf-commctrl-taskdialogindirect) 创建标准确认窗，默认选择“否”。通过 [回调](https://learn.microsoft.com/en-us/windows/win32/api/commctrl/nc-commctrl-pftaskdialogcallback) 在创建时验证并保存这个提示的直接所有者、进程、线程和窗口身份。取消时只向它投递 [TDM_CLICK_BUTTON](https://learn.microsoft.com/en-us/windows/win32/controls/tdm-click-button) 的否决请求。收到销毁通知并退出内层对话框后，才在同一线程关闭保存窗，最后由应用关闭面板。只有按钮回调和返回值都明确同意时才允许覆盖。缺少公共控件 v6、身份不符或提示创建异常都会拒绝覆盖。

## 并发与提交

- [OnOverwrite](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifiledialogevents-onoverwrite) 在用户确认前取得文件的卷、文件标识、大小与创建、修改、变更时间。等待用户决定期间不锁文件。最终选择的完整路径必须匹配确认的路径，才能使用该快照。
- [文件事务](src/export/native/file.rs) 固定目标所在目录，拒绝重解析点形式的直接父目录和目标文件。写入同目录独占的新临时文件，每 256 KiB 复核原窗口及取消状态，完成后同步文件内容。覆盖已有目标时，重新打开文件并阻止并行读写，核对快照和提交前路径所对应的身份。被删除、替换、占用或修改的目标会使本轮失败。
- 取消与提交以同一原子状态竞争。提交前取消会清理临时文件，提交一旦取得执行权便不会回滚。使用 [FILE_RENAME_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_rename_info) 在同一目录切换文件名。新文件不允许替换，两个并行创建者只能有一个成功。已确认的覆盖使用[允许替换且原文件句柄仍有效的重命名标志](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/ns-ntifs-_file_rename_information)。不支持相应语义的文件系统返回失败，不会先删除原文件或直接截断写入。
- Windows 重命名没有按目标文件标识做条件提交的接口。覆盖保护依赖最后一次按路径复核和持有中的文件句柄。其他进程刻意在该复核与重命名之间替换目录项的极短竞态未被排除。网络文件系统、断电恢复、同步盘供应商及超长路径没有在本机得到完整覆盖。后续格式可以复用取消、身份检查、目录固定与提交过程，但需要单独定义格式验证、筛选和编码方式。

## 重复验证

在仓库根目录运行。Windows 原生场景要求 64 位 PowerShell 7.4 以上、Python 3、空闲的 Alt+Space 和独占的交互桌面。默认覆盖中英文与 96、120 DPI 两块屏幕。`-Languages en -Dpi 96` 可运行单组。系统覆盖提示的辅助脚本识别中文和英文，其他系统语言需要增加匹配。运行前确认临时目标二进制为本工作树的 `native-tests` 构建。

```powershell
cargo test --offline --locked -p lexift-platform --all-features export::
pwsh -NoProfile -File scripts/export/run.ps1 -Check
cargo build --locked --release -p lexift-next --bin lexift-next --features native-tests
pwsh -NoProfile -File scripts/export/run.ps1 -Binary target/release/lexift-next.exe
pwsh -NoProfile -File scripts/export/run.ps1 -Binary target/release/lexift-next.exe -LateImage
pwsh -NoProfile -File scripts/export/run.ps1 -Binary target/release/lexift-next.exe -PendingOverwrite
```

- `-Check` 编译测试夹具并自检独立解码器，完全离线，不打开窗口。`-Quick` 验证取消和默认名保存，完整套件还核对非法后缀、测试范围、拒绝覆盖、确认期间并发改写、锁定与解锁重试、中文空格、大写和省略后缀、重复热键关闭、外部前台保护以及最近使用顺序。
- `-LateImage` 使用独立的新配置，在文字来源到达前用向下键选中图片保存。验证 700 ms 后文字分组出现且选中行仍指向原图，直接按 Enter 打开对话框。保存后检查成功提示、原应用焦点、像素及 SQLite 命令记录。
- `-PendingOverwrite` 在系统覆盖确认窗中再按全局热键，检查确认窗、保存窗和面板都已关闭，已有文件摘要和最后写入时间未变。随后再次打开面板和保存对话框，核对最近命令和取消后的输入焦点。最后激活另一个受控前台窗口，在该窗口下请求热键关闭并核对焦点不变。
- [独立解码器](../../scripts/export/verify.py) 只使用 Python 标准库，检查 PNG 签名、分块 CRC、尺寸、颜色类型、解压边界及逐行滤波，再比对 300 × 180 的全部像素。包括 1,440 个半透明像素、6,400 个透明像素及其 RGB。负样本只修改透明区域一个红色通道，验证器必须拒绝。
- 每个语言与 DPI 组合使用新的随机测试身份。合成上下文由 `target/m3/profiles/<id>/context` 传入，不接触真实剪贴板。目标目录仅限 `target/m6/export/<id>` 的直接文件。测试将每一级目录固定，拒绝重解析点。证据放在 `target/m6/verification/<UTC>`，仅保存判定结果、受控面板截图和无路径的阶段记录。原生文件对话框不截屏。运行结束后一小时内可用 `pwsh -NoProfile -File scripts/export/check.ps1 -Run <UTC>` 离线复核对话框归属、DPI、像素与最近命令的表结构、内容和时间戳。
