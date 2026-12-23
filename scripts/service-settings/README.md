# 翻译服务设置原生回归

在仓库根目录运行。需要 PowerShell 7.4、Python 3.11 及以上版本和解锁的 Windows 桌面。默认跑英语和简中各两组，96 DPI 使用 688 × 500 窄窗，120 DPI 使用 930 × 650 窗口。两种语言均覆盖浅色和深色。交互执行期间独占桌面，真实 Alt+Space 被占用或缺少指定 DPI 即停止。

~~~powershell
pwsh -NoProfile -File scripts/service-settings/run.ps1 -Check
cargo test --locked -p lexift-service-settings
cargo build --locked --release -p lexift-next --bin lexift-next --features native-tests
pwsh -NoProfile -File scripts/service-settings/run.ps1 -Binary target/release/lexift-next.exe
~~~

`-Check` 仅加载辅助脚本并验证固定请求契约。单组复测可追加 `-Languages zh -Dpi 96`。不可将普通发行版传给交互脚本。每组独立生成测试身份，通过测试专用 PID 与热键握手后再操作。点击以自有窗口和页面实际可滚动区域为边界，弹窗等动画结束再命中。通过自有设置窗口、受控面板和退出命令完成回收。

## 证据与适用范围

每条记录放在 `target/m8/services/<UTC>/`。会话记录含二进制 SHA256。检查记录、结果和客户区截图只涉及合成数据，出现可见密钥或口令编辑器时拒绝截图。失败保留检查阶段、控件标识与脚本行号，省略输入值、文件路径和请求正文。测试配置使用 `target/m3/profiles/` 中的新身份，凭证只在进程内存中，复制改用隔离槽位。操作脚本不读取系统凭证、用户的剪贴板或其他窗口。

- 保存合成密钥，检查 UIA 和 TOML 不含明文。Esc 与默认回车取消删除，明确选择后再删除。
- 拒绝错误 URL，取消还原默认值。保存回环地址和受保护请求头。检查连接、同步目录、禁止启用嵌入模型、搜索和启用两项文本模型。
- 回环端点只绑定 127.0.0.1 的随机端口，校验单项和批量检测只发送固定短测试。取消确认零请求，首项失败继续，停止取消队列，跳过保留下一个任务。模型暂时消失后仍能看到不可用项，恢复同步后可继续配置。
- 校验温度范围、流式开关、模型选择零联网、提示词必要占位符、恢复与撤销。最后用独立 Python TOML 读取器验证实际存储。

本套件不证明真实服务配额、质量、网络兼容、Windows 凭证管理器的生产链路或系统剪贴板历史排除能力。对应协议、持久化和平台能力另行验证。

## M8 复测记录

2026-12-14 的 `20261214T151133.8300268Z` 使用 SHA256 为 `4108F4FAEBD90FD591E978FE6C08FAEFDFF3ABF65541E0FA6B29CC52083FF7E9` 的 Release 原生测试副本。四组均通过，合计 40 次目录请求、104 次能力请求、24 次固定检测，夹具拒绝请求数为零。更早的 `20261214T150350.4625534Z` 复现了窄窗点中被裁剪标签，`20261214T151000.4818824Z` 复现了确认窗动画期间的点击失效。这两次属于原生自动化命中错误。另有 GPUI 测试在 `target/m8/service-suite5.log` 复现了初始回车触发删除的问题，改为应用共用确认组件后，取消和键盘明确确认均已复测。此记录仅适用于上述构建，候选版本需要重新运行。

## 通过设置发起翻译

通过模型与提示词配置的独立 TOML 核验后，脚本使用同一临时配置和凭据，从快捷面板打开翻译。回环服务检查真实模型、温度、目标语言和合成请求头是否到达。先测普通响应，再切换流式模型。受控端分块发出含中文及推理字段的 NDJSON，分别完成、提前断开，检查中间态不可复制、完整输出逐字摘要一致、断流后清空和明确错误。此流程不向远程模型发送文字。

## 固定窗口切换提供商

运行 `pwsh -NoProfile -File scripts/service-settings/switch-provider.ps1 -Check` 检查纯协议对照。真实窗口需 `-Binary <宿主> -Sha256 <宿主摘要> -Language zh -Dpi 120`。语言接受 en 和 zh，DPI 接受 96 和 120，四个组合逐次执行。设置中心在另一块屏幕。合成 Ollama 流阻塞在首个增量，随后切换到合成 DeepL。检查进行中的标题、完成后的重译按钮、重译结果及复制摘要。为本次独立测试文件追加注释制造外部版本变化，确认发送数没有增加。用户重试只新增一次请求。输出在本工作树 `target/preferences/`。该脚本不启动真实模型，不访问系统凭证。

## 兼容协议、模型归属与固定窗口语言

先运行 `pwsh -NoProfile -File scripts/service-settings/routes.ps1 -Check` 检查脚本和回环服务。用 `./scripts/service-settings/routes.ps1 -Binary $exe -Sha256 $hash -TitleProof` 在解锁的桌面串行测两种提供商、两种界面语言与两档 DPI 的全部组合。可用 `-Provider lmstudio|deepseek`、`-Language en|zh` 和 `-Dpi 96|120` 缩小复现范围。DPI 指翻译窗，设置在另一块屏幕。宿主须为单独构建的 native-tests Release。每组使用全新测试目录、合成认证和本机服务，不调用外部提供商或写入真实剪贴板。

每组在同一固定窗验证原生、Chat Completions 和 Responses 路由。受控服务检查字段、模型标识、消息顺序及请求总数。对实例迁移、推理能力变化先阻断，再恢复并重试。额外的 `-TitleProof` 在最后一个结果上切换语言并切回，检查 HWND、系统标题、无障碍控件、原文与译文保持、配置摘要及无额外请求。真实服务版本和账号仍需单独验证。
