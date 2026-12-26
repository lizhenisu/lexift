# 基础框架与设置

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 首次运行与生命周期

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| F-01 | 旧版正常启动和 --background 均静默，重复启动不拉起主页 | 保留单实例，新增一次性提示和可恢复入口 | 在有旧配置的隔离账户首次启动，只有新版默认值和空历史。提示约 5 秒，焦点不移，第二次启动无重复提示。同版并发启动只留一套监听和托盘 | `lexift-app/src/bootstrap.rs` `windows/instance.rs` `features/main-usage-guide.md` 计划 | [原生通过](../m7-results.md)、[环境未覆盖](../m7-results.md)、[实际失败](../deployment-results.md)、[自动化通过](../deployment-results.md)、[原生通过](../deployment-results.md) |
| F-02 | 旧版关闭最后一个普通窗口仍驻留，托盘异常时有可见入口 | 重做失效恢复，保留无窗口后台 | 分别让托盘及面板热键成功、失败，共四种组合。仅热键失败须能从托盘改键，双失败首次与重启均只开一个设置窗口，可重试、修改或退出，任一恢复后可继续使用 | `lexift-app/src/bootstrap.rs` 计划 | [自动化通过](../m4-results.md)、[原生通过](../m4-results.md) |
| F-03 | 旧版只允许设置进入任务栏及 Alt+Tab | 按新角色重做，增加独立图片编辑器、录屏预览与视频编辑器 | 首帧前确定身份。检查实际两种 Shell 列表及首次闪现，逐窗在两屏移动、最小化、还原、关闭重开。编辑状态保留到关闭，旧窗口条目消失，辅助窗均不出现 | `windows/window_shell_policy.rs` 计划 `releases/screen-interaction-validation.md` | [原生通过](../system-results.md)、待验 |
| F-04 | 窗口关闭释放组件、绘制表面、挂钩、回调和未交付工作 | 保留按需重建，按实例核对完成事件 | 每类窗口 100 次开关，记录 HWND、GDI、USER、句柄、线程、内存及 GPU，关闭后等候事件沉降。故意延迟异步响应并复用相同目标，旧代不得更新或重开窗口。后台服务单独计量 | `windows/memory.rs` `windows/window_shell_policy.rs` `releases/pin-exit-stability.md` `releases/slint-software-buffer-stability.md` | [原生通过](../m7-results.md) |
| F-05 | 旧版工作集可在空闲两分钟后下降，私有提交未同步下降 | 保留低占用目标，分别报告真实释放和驻留页修剪 | 记录无窗口稳定 30 秒与超过 2 分钟的 CPU、工作集、私有字节、GPU。中途重开取消闲置动作，检查后续唤出首帧和输入延迟。禁止仅记录修剪后最小值 | `windows/memory.rs` `releases/release-performance.md` | [原生通过](../m7-results.md) |
| F-06 | 新增面板启动、搜索与后台基线 | 新增分段测量 | 同机 Release 冷启动到后台可用、热键到可输入、输入到结果上屏分别记录中位数与 P95，分列上下文耗时。首测目标 1 s、首次 200 ms、再次 100 ms、搜索 50 ms、常规交互 60 fps、空闲 CPU 0.1% 和工作集 50 MiB，超标保留原始分布并分析 | 计划 | [原生通过](../m7-results.md)、[实际失败](../m7-results.md)、[实际失败](../system-results.md)、[自动化通过](../system-results.md)、[原生通过](../system-results.md) |
| F-07 | 旧版多入口分散回调 | 合并为命令目录与统一调度，保留入口特有时序 | 面板、托盘、热键及对象菜单触发同一命令，校验条件、名称、图标、实际参数、取消和完成一致。并发重复无二次写入，关闭所属窗口不遗留任务。禁止加载未授权插件 | `lexift-app/src/wiring.rs` `lexift-core/src/command.rs` 计划 | [自动化通过](../system-results.md)、[原生通过](../system-results.md)、待验 |

## 设置、语言与交互

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| F-08 | 主页四类使用指南，显示实际已注册快捷键和不可用原因 | 合并到设置中心，保留托盘和面板直达 | 检测按键冲突、无键、OCR 停用、记录后未保存、注册失败旧键保留。指南实时显示有效值，不启动服务或下载。重开时只读取当前状态 | `lexift-ui/src/usage_guide.rs` `features/main-usage-guide.md` `releases/main-usage-guide.md` | [自动化通过](../system-results.md)、[原生通过](../system-results.md) |
| F-09 | 设置分区、收窄侧栏、独立滚动、键盘导航 | 重做通用、外观、快捷面板、快捷键、隐私与数据、使用指南、关于，逐功能接入服务和工具选项 | 从托盘和面板分别打开，重复请求复用窗口并从最小化恢复。窄宽切换、放大字号、中英双向切换，Tab、Shift+Tab、方向键、Enter、空格、Esc 逐层操作，所有真选项可到达，无占位项 | `ui/settings.slint` `bridge/settings_window.rs` `features/settings-ergonomics.md` 计划 | [原生通过](../m7-results.md)、[原生通过](../system-results.md)、待验 |
| F-10 | 浅、深、系统主题，窗口即时更新 | 保留三种，新增六色和可辨识的预览 | 默认柔紫，依次试湖蓝、青绿、暖橙、玫粉、石墨，在浅深模式逐项检查正文、弱化文字、选中、悬停、按下、禁用、错误和键盘焦点。系统切换仅影响跟随项，各窗口同步，重启复核 | `lexift-ui/src/theme.rs` `settings_theme_tests.rs` 计划 | [原生通过](../m7-results.md)、[环境未覆盖](../m7-results.md) |
| F-11 | 主题选择图、颜色切换与图标可访问性 | 重做为三个主题缩略图、六个带名称色块，Lucide SVG | 每次仅一项已选，颜色外圈和勾选图标与键盘焦点独立，窄窗 100%／125% 不截断，定位相同列与间距的实际像素。图标按钮用本地化名称，工具提示在边缘翻转，滚动、切页和最小化退役 | `settings_hint_tests.rs` `ui/settings.slint` 计划 | [原生通过](../m7-results.md) |
| F-12 | 旧版有 12 个界面区域设置，目标语言单独保存 | 按用户确认的长期范围，仅保留简体中文与英语界面。翻译与 OCR 语种单独维护 | 初始简中匹配与英语回退。设置仅有两项，在 100% 和 125% 下双向切换并重启。检查窗口、菜单、快捷键、错误、命令、无障碍名称和插值。保留正文、输入法、译文、草稿、翻译目标及独立 OCR 语言偏好 | `domain/ui_language.rs` `features/i18n.md` 计划 | [原生通过](../m8-results.md)、[自动化通过](../m4-results.md)、[原生通过](../m4-results.md)、[实际失败](../m4-results.md)、待验 |
| F-13 | 保存版本化 TOML，缺失文件有默认值，拒绝损坏或未来版本 | 保留原子替换和兼容性检查，新版不迁入旧版数据 | 空目录、权限不足、只读、写入中断、无效枚举、畸形 TOML、未来版本各一次。保护旧文件，显示可恢复错误，取消不创建文件，恢复后可重试。数据目录和凭证标识分离 | `lexift-config/src/store.rs` `lexift-config/src/schema.rs` `lexift-config/src/paths.rs` | [自动化通过](../m4-results.md)、[原生通过](../m7-results.md) |
| F-14 | 即时开关、语言与主题，文本完成后校验，连接和热键有独立草稿 | 保留按字段合并和失败回退 | 多个字段快速交错提交，中间项写入失败，其他已保存项不回退，失败项保留可重试值，状态提示对应正确请求。再打开后核对运行状态与磁盘一致 | `domain/settings.rs` `features/settings-ergonomics.md` | [自动化通过](../m4-results.md)、[原生通过](../m4-results.md) |
| F-15 | 已打开窗口保留未保存输入和弹层，关闭前保护草稿 | 保留，关闭及重置明确作用域 | 跨页和跨服务编辑，最小化并跨屏恢复，比较完整客户区、滚动、焦点和输入。关窗默认继续编辑，Esc 保留，显式放弃才销毁。重置设置与清空历史分别确认，取消零写入，已提交请求不因关闭重发 | `bridge/settings_window.rs` `features/settings-ergonomics.md` 计划 | [原生通过](../m4-results.md)、[原生通过](../m8-results.md)、[实际失败](../m4-results.md)、[自动化通过](../m4-results.md)、待验 |
| F-16 | 关于页包含版本、项目、问题反馈、许可入口 | 保留固定目标和本地化失败反馈 | 核对 Cargo、EXE、安装器及关于版本一致，页面渲染和切换不联网。键盘和鼠标触发每个目标一次，注入浏览器失败并检查可重试，关闭后不回调旧实例 | `lexift-ui/src/about.rs` `windows/browser.rs` | [原生通过](../m7-results.md)、[原生通过](../m4-results.md)、[自动化通过](../m4-results.md) |
| F-17 | 独立多窗口需按能力和来源分配资源 | 重做边界，按功能 crate 组织 | 构建锁文件依赖图无环，新版不含 Slint。功能模型可独立测试，平台句柄在适配层，磁盘、网络、模型解析不占 UI 线程。大输入、快速重开、提交中取消时队列与缓存有界，退出后无残留工作进程 | `architecture/workspace.md` 计划 | [自动化通过](../system-results.md)、[原生通过](../system-results.md)、待验 |

## 证据边界

旧版设置历史包含最小化后空白、焦点圈残留和带草稿重复打开的问题。复测应比较恢复前后的真实客户区，不能沿用历史截图。旧版性能文档混有多个渲染器与更早版本，不能直接作为 rc.18 同机基线。
