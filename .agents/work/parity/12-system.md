# 系统集成、共存与交付

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 运行身份和入口

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| W-01 | 当前用户安装，单实例与托盘按产品区分 | 保留 Windows 首发，重建独立 Next 身份 | 检查进程映像、产品 ID、互斥体、通知消息、窗口类、图标、安装目录及卸载键均与 Lexift 分离。两个启动顺序各跑一次，重复启动退出新进程，不激活已有窗口。旧版样本配置、资源和凭证引用保持不变 | `windows/instance.rs` `windows/tray.rs` `packager.toml` 计划 | [原生通过](../m7-results.md)、[环境未覆盖](../m7-results.md)、[原生通过](../deployment-results.md)、[实际失败](../deployment-results.md)、待验 |
| W-02 | 托盘主操作原为打开主页，右键菜单独立请求 | 合并主页到指南，单击唤出面板，右键保留可用命令 | 核验从通知区和溢出面板用鼠标、Win+B、Shift+F10 或菜单键进入。旧入口逐一映射指南、设置、图片历史、打开图片、剪贴板图像及文字贴图、取消全部穿透、隐藏／恢复、恢复上次关闭、管理贴图、截图预设、退出。按能力可用，未接线项不露出 | `lexift-ui/src/tray_menu.rs` `ui/tray-menu.slint` `windows/tray.rs` | [原生通过](../system-results.md)、待验 |
| W-03 | 菜单方向键、Home／End、Enter／空格、Esc、首字符、外部关闭 | 保留本地化、焦点恢复和一次请求一次动作 | 鼠标锚点及 Shell 图标真实键盘范围分别测，长标签按工作区夹紧。首字符唯一执行、重名循环。显式取消且仍有焦点才回通知区，外点不抢焦点。两屏各鼠标与键盘至少 20 轮，快速重开不受旧代回调影响，菜单关闭后再执行 | `platform/tray-menu.md` `releases/tray-menu-stability.md` | [原生通过](../system-results.md)、[环境未覆盖](../system-results.md) |
| W-04 | Explorer 重建通知区图标 | 保留故障恢复，区分消息注入和真实重启 | 隔离桌面实际重启 Shell，图标应重新登记一次，键鼠操作仍有效，旧版与新版图标不相互覆盖。注入添加或版本设置失败，清理半注册状态。托盘与热键均失败时设置中心可重试或退出 | `windows/tray.rs` 计划 | [原生通过](../m3-results.md)、[环境未覆盖](../system-results.md)、[原生通过](../deployment-results.md)、[实际失败](../deployment-results.md)、待验 |
| W-05 | 现有翻译 Alt+X、标注 Alt+A、OCR Alt+T、截图 Alt+S，另有固定 Alt+1 和录制期间两键 | 保留独立入口，增加 Alt+Space，统一热键录制及冲突检查 | 验证 Ctrl、Alt、Shift、Win 与 A–Z、数字、F1 至 F12、空格及按 Shift 后改变的字形。单修饰键、无修饰键、多主键、重复、固定键冲突和系统占用明确拒绝。截图内 Alt+W 等局部键不滥注册为全局 | `domain/runtime_config.rs` `windows/hotkey.rs` `domain/recording_hotkeys.rs` 计划 | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[原生通过](../system-results.md)、[原生通过](../deployment-results.md)、[实际失败](../deployment-results.md)、待验 |
| W-06 | 设置录制、取消、注册、替换及回滚 | 保留实际键优先，保护用户原热键归属 | 按 Esc 取消、失焦、重复改键、系统占用、旧版占键和落盘失败各一轮。旧组合仍能触发原实例，失败保留草稿和反馈。成功后旧键释放，指南与提示同步，重启复核。退出后由夹具重新占用全部已释放键 | `runtime/hotkey_manager.rs` `windows/hotkey.rs` `releases/screenshot-hotkey.md` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[原生通过](../system-results.md)、[原生通过](../deployment-results.md)、[实际失败](../deployment-results.md)、待验 |
| W-07 | 登录自启动，关闭启动项及安装路径变更后修正 | 保留用户级选择，独立值名和正确引号 | 默认不注册。开关后检查仅 Next 的 Run 值变化，带空格和非 ASCII 路径正确。隔离账户实际注销登录验证静默后台与热键，升级后检查路径，权限拒绝保留前值，卸载仅清自己的值 | `windows/autostart.rs` `releases/release-checklist.md` | [自动化通过](../m7-results.md)、[原生通过](../m7-results.md)、[环境未覆盖](../m7-results.md)、[原生通过](../deployment-results.md)、[自动化通过](../deployment-results.md)、[实际失败](../deployment-results.md)、待验 |

## 平台服务与资源

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| W-08 | PMv2 DPI 感知、长路径和普通用户权限 | 保留物理像素与应用坐标的精确边界 | 检查实际 EXE 清单、两屏 DPI、工作区边缘、负坐标及任务栏避让。用按线程 PMv2 的观察器比较客户区与帧像素。高权限目标不提升当前应用，获取或注入失败给出安全回退 | `assets/windows/app.manifest` `windows/screen.rs` `platform/windows-selection-compatibility.md` | [自动化通过](../deployment-results.md)、[原生通过](../deployment-results.md)、待验 |
| W-09 | 被动窗口不夺前台，独立编辑窗口进入任务切换 | 按新角色策略重做，不依赖标题或语言 | 首次显示、激活编辑、固定、拖动、DPI 切换、菜单与系统对话框、关闭重开都核对任务栏及 Alt+Tab。无权限或准备失败不能短暂泄露辅助窗口。关闭后撤销至所属线程的监听和消息，继续输入原应用 | `windows/window_shell_policy.rs` `windows/popup.rs` 计划 | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[原生通过](../system-results.md)、待验 |
| W-10 | 低级输入回调、目标识别、鼠标穿透和跨线程派发 | 保留专用线程与有界投递，防止 UI 阻塞系统鼠标 | 高频划词同时首次开标注和菜单，计量指针延迟和来源窗口点击。回调不读 UIA 正文、不做磁盘操作，关功能后停止监听，重新启用没有双派发。切出时主应用仍收到 Ctrl+C、Ctrl+X、Ctrl+Z 和鼠标滚轮 | `windows/hook_thread.rs` `platform/mouse-input-isolation.md` `platform/selection-input-isolation.md` | [原生通过](../system-results.md)、待验 |
| W-11 | Windows 剪贴板文本、图像、文件及敏感排除标记 | 保留版本检查、所有权与格式边界 | 普通文本 UTF-16、DIBV5 方向与 Alpha、单文件路径、剪贴板忙、无效头部、序列变化。敏感项标记和模拟获取恢复由面板与历史两矩阵交叉复测。白名单夹具以外不读取或打印正文，不在真实用户剪贴板做破坏性试验 | `windows/clipboard.rs` `windows/clipboard/image.rs` `windows/clipboard_selection.rs` | [自动化通过](../system-results.md)、[原生通过](../m6-results.md)、[环境未覆盖](../system-results.md)、待验 |
| W-12 | 系统凭证管理器，普通配置仅保存引用 | 保留平台凭证服务，隔离命名空间 | 用随机测试引用和非真实凭证，在隔离用户内读写、删除、缺失、不可用及事务恢复。拒绝越界引用，凭证值不出现在错误、日志或数据库中。卸载保留数据时仍可用，明确清除时仅清本安装所属引用 | `credential/windows.rs` `lexift-app/src/llm_credentials.rs` | [原生通过](../m3-results.md)、[自动化通过](../deployment-results.md)、[原生通过](../deployment-results.md)、待验 |
| W-13 | Windows 语音、浏览器入口、用户级配置、日志与崩溃诊断 | 保留各自故障隔离及最小记录 | 无语音包或浏览器失败可恢复。只有明确点击才打开固定 URL。诊断用类型、耗时与计数，禁止写原文、图片、个人路径、密钥。检查普通、错误与崩溃路径、日志轮转和磁盘不可用时不阻塞 UI。旧版滚动日志最多 5 份 | `windows/speech.rs` `windows/browser.rs` `lexift-observability/src/tracing.rs` `lexift-observability/src/panic.rs` | [自动化通过](../system-results.md)、[原生通过](../system-results.md)、待验 |
| W-14 | 窗口、模型、截图、编码和播放的原生生命周期 | 保留平台抽象，按实际退出顺序验收 | 设置、贴图管理、录制、导出、播放、模型下载中分别退出。撤销托盘、热键、输入桥、订阅及任务。临时文件和锁释放。记录退出码及遗留线程、进程、GPU、句柄归属。不能通过杀掉应用或让工作集变小判定正常退出 | `lexift-app/src/bootstrap.rs` `releases/pin-exit-stability.md` `releases/recording-preview-validation.md` | [原生通过](../system-results.md)、[实际失败](../media-results.md)、[原生通过](../media-results.md)、[原生通过](../scrolling-picture-results.md)、待验 |

## 安装、升级、卸载和切换

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| W-15 | 旧版 NSIS 当前用户安装，独立产品元数据与本地化 | 重做为单一 Next 安装包，按已确认计划不交付便携包 | 干净账户无管理员权限安装，确认开始菜单、桌面选项、EXE 图标、卸载条目、版本、语言、普通启动、二次启动和退出。核对安装器与可执行文件实际路径，排除错误命中开发版。模型和旧版文件不被误用 | `packaging/windows/installer.nsi` `scripts/verify-release.ps1` 计划 | [原生通过](../m7-results.md)、[环境未覆盖](../m7-results.md)、[原生通过](../deployment-results.md)、[实际失败](../deployment-results.md)、待验 |
| W-16 | 同产品升级与启动项路径变更，旧版降级保护 | 保留独立 Next 升级链 | 用同一 Next 产品 ID 前序测试包先写隔离配置、命令历史和测试凭证，升级后读回。安装目录或权限变化、运行中升级、取消、失败后仍能安全启动原版。禁止把旧 Lexift 当作同一产品卸载。变更前后核对登记项差异 | `packager.toml` `packaging/windows/installer.nsi` `releases/release-checklist.md` | [自动化通过](../m7-results.md)、[原生通过](../m7-results.md)、[原生通过](../deployment-results.md)、[自动化通过](../deployment-results.md)、待验 |
| W-17 | 卸载默认保留数据，明确删除另行选择 | 保留安全默认，限定删除作用域 | 只在隔离安装环境分别卸载新、旧两版，逐次重测另一版启动、配置及快捷键。确认当前版本的程序、卸载键、启动项、快捷方式和对应托盘登记消失。默认保留及明确清除合成数据各测。拒绝空路径、链接越界和目录归属不明时递归删除 | `packaging/windows/installer.nsi` `scripts/verify-release.ps1` 计划 | [原生通过](../m7-results.md)、[自动化通过](../deployment-results.md)、[原生通过](../deployment-results.md)、[环境未覆盖](../m7-results.md)、[实际失败](../deployment-results.md)、待验 |
| W-18 | 正式候选完整性、校验和、许可证与回退 | 重做为可复核的版本对应关系 | 格式、严格 Clippy、单元、集成、实机、Release 各自退出码与跳过数齐备。比对 Cargo、PE、安装与关于版本。按最终安装器字节复算 SHA256、签名状态、第三方许可、禁止数据及构建摘要。仅推送已验证新版提交，保留旧标签与回退包。主分支切换及公开发布单独授权 | `scripts/package-release.ps1` `scripts/sign-windows.ps1` `releases/release-checklist.md` 计划 | [原生通过](../m7-results.md)、[自动化通过](../m7-results.md)、[自动化通过](../deployment-results.md)、[环境未覆盖](../m7-results.md) |

## 登录与迁移验证范围

W-07、W-12、W-16 的 [三次开机记录](../deployment-results.md)包括真实升级、迁移后的静默登录、禁用后不启动、默认卸载保留本轮合成凭证。补充的注销测试确认了系统启动时间不变、两次登录会话更新、真实拒写反馈、原值保留、恢复权限后的成功重试与禁用后不再启动。另已核对随机凭证写入、替换与故障回滚。仍需确认凭证系统整体不可用及完整安装的清除范围。仅在专机测试合成数据。普通测试包的原生通过不能代替最终候选复测。

## 旧版隔离核对

旧配置目录名 Lexift，普通文件 config.toml，Local 数据含日志、加密历史和 OCR 资源。旧 Credential Manager 前缀为 Lexift/，旧启动项值名 Lexift，互斥体为 Local\Lexift.SingleInstance.0.1，产品标识为 com.lexift.app。每一处都应独立检查。旧安装模板有按用户选择清理特定 DeepL 引用等旧逻辑，禁止移植成命中旧凭证或任意前缀的宽泛清理。

旧根 Cargo 版本是 rc.18，packager.toml 内仍写 rc.14。旧版发布清单中的“首次或重复启动时打开主窗口”也早于静默启动变更。核对现有安装包时应以文件真实元数据、运行行为和对应提交为准，不能直接继承文档中的通过勾选。
