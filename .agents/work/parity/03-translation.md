# 翻译、服务与凭证

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 翻译会话

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| T-01 | Alt+X、划词工具条、OCR 及新增面板打开翻译 | 共享执行，保留无选区时的手动输入 | 有选区自动翻译。确认空选区时给可编辑空窗且零请求。读取异常保留明确原因。普通唤出不模拟复制，主动取词遵守面板备份规则。面板命令只使用所选来源 | `platform/windows-selection-compatibility.md` `ui/popup.slint` 计划 | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md) |
| T-02 | 被动显示不激活，第一次主动点击即可编辑，未固定窗自动关闭 | 保留独立窗口和被动焦点保护 | 光标四角、多屏任务栏旁首开，在原应用继续键入，首次按下编辑、选择、拖动和滚轮均有效。外部按下或后续前台变化关闭。语言菜单输入、首次显示不误关，不上任务栏 | `bridge/popup.rs` `windows/popup.rs` `features/translation-popup.md` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-03 | 固定、取消固定、多会话、标题拖动和八向调整 | 保留会话独立且仅复用活动未固定槽 | 固定 A，翻译 B、C，分别换语言和关闭。A 内容与任务不串台，未固定新捕获恢复自动来源。手动大小在本次会话有效，跨屏与垂直贴边还原后四角和上下边仍可用，最小尺寸不锁死，窗口不相互完全遮蔽 | `bridge/popup.rs` `domain/translation.rs` `features/translation-popup.md` `platform/resize-performance.md` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-04 | 编辑原文、Ctrl+Enter 或翻译按钮提交，失败可重试 | 保留最新草稿优先，避免重复付费请求 | 多行粘贴、光标选区、中文组字、普通 Enter 换行、快捷键提交。编辑中旧结果和复制反馈不覆写输入。错误后修正再试，停用服务不得自动切换或重发 | `ui/popup.slint` `runtime/translator_runtime.rs` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md) |
| T-05 | 双语言选择器，源为自动或 9 种，目标 12 种 | 保留会话与全局设置分离 | 逐项尝试源英、中、日、韩、德、法、西、意、葡，目标额外繁中、英式英语、巴西葡语。选择即按当前正文重新请求，不改全局。测试长菜单、首尾项、滚动、跨屏移动、外点取消与键盘回焦 | `bridge/language_menu.rs` `providers/deepl_api.rs` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md) |
| T-06 | 长原文与长译文独立滚动，按实际字体换行增高 | 保留内容自适应，优先保证结果可读 | 含空行、宽字符、长连续串和长报错，核对首末行都可见，标题及操作稳定。连续长短切换、缩放时内容不被裁掉。自动增高不误记手动尺寸，跨 DPI 后按工作区约束 | `translation_layout_tests.rs` `features/translation-result-layout.md` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-07 | 原文、译文复制和朗读，可停止语音 | 保留分对象反馈 | 分别复制编辑草稿与完整译文，逐字粘贴比对。原位对号约 1.5 秒恢复。生成未完成或出错不得把半段当成功译文。手选源优先，自动源用检测语言，目标用会话语言。切换会话、停止、无语音包、关窗后不得残留播放或错误状态 | `domain/copy_feedback.rs` `windows/speech.rs` `features/copy-feedback.md` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |

## 服务协议与输出

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| T-08 | 默认 DeepL，区分 Free／Pro 端点，显式或自动源，目标地区码 | 保留官方适配 | 回环测试核对端点选择、请求和语言代码、检测结果。覆盖缺少凭证、400、403、413、429、456、5xx、超时、空翻译、畸形 JSON 及迟到结果。实网需独立获授权凭证与额度，测试不输出内容 | `providers/deepl_api.rs` `lexift-translate/src/registry.rs` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-09 | Ollama 原生模型列表、能力探测和聊天生成 | 保留原生与兼容协议分离 | 检查 tags、show、chat 的实际请求、系统消息与用户内容隔离，文本模型可选，云端或仅嵌入模型不冒充本地文本模型。独立断流、离线及强制思考模型复测 | `providers/llm.rs` `domain/llm.rs` `features/llm-providers.md` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-10 | LM Studio 原生模型与聊天，兼容协议模型关联 | 保留精确模型身份，禁用猜测映射 | 核对原生 v1 端点、请求不存储且无会话历史和工具，关联模型 key 或已加载实例 ID。用同显示名不同 ID 及未载入模型测试实际翻译，原生和两种兼容协议独立记录 | `providers/llm.rs` `features/llm-providers.md` | [原生通过](../m8-results.md)、[自动化通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-11 | DeepSeek 默认 HTTPS，模型、思考和采样依据可用能力 | 保留并跟踪服务版本 | 核对 models 与 chat/completions。旧版思考模式禁用温度、Top-P 仅 0.95 到 1，非思考模式禁用 Top-P。新旧同配置对照实际请求字段。明确不支持时给原因，不泄露推理内容 | `providers/llm.rs` `domain/llm.rs` `features/llm-providers.md` | [原生通过](../m8-results.md)、[自动化通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-12 | 原生、OpenAI Chat Completions 与 Responses 各有地址、认证与头配置 | 保留兼容网关路径及响应检查 | 切换协议保留各自草稿。部署路径仅追加资源路由，不重复 v1。检查 Bearer 或自定义认证互斥、IPv6、域名、根地址、重定向拒绝和证书失败。只接收完整 assistant 正文，拒绝工具调用、拒答、截断或非法返回 | `domain/llm.rs` `providers/llm.rs` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-13 | 按模型控制流式，预设开启，完整生成与模型测试另走非流式 | 保留分块解析、合并更新及取消 | Ollama NDJSON、LM Studio 原生 SSE、Chat Completions SSE、Responses SSE 逐字节分割 UTF-8，含空白和推理事件。增量拼接等于最终正文，缺终止状态、断网或非法 UTF-8 不得成功。滚到底才跟随，回看不跳，新任务重置，关闭后旧增量无效 | `providers/llm/stream.rs` `runtime/translator_runtime.rs` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-14 | 旧版大模型连接／发现／生成有界等待及取消 | 保留无隐式重试，分开报告协议和译文质量 | 旧超时分别为 5、10、120 秒。受控慢响应、并发固定窗、切换服务、关窗再开，确认取消与回退行为。另用可授权真实模型的固定语料检验术语、换行、数字、标点和目标语言，记录首字与总耗时，不留正文 | `providers/llm.rs` `features/llm-providers.md` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |

## 服务与模型设置

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| T-15 | 启停 DeepL、Ollama、LM Studio、DeepSeek，连接修改显式应用 | 保留独立保存和真实启用状态 | 当前服务失效时禁止发起新翻译，已开始任务保留冻结设置。交错启停、地址编辑、切换页面、保存失败和取消，确保状态指示只反映最近保存结果，其他服务不受影响 | `llm_settings/enable.rs` `llm_settings/connection.rs` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md) |
| T-16 | 同步目录、搜索、筛选能力、加减模型、离线保留 | 保留用户选择，不管理权重 | 同步只读取目录，新模型不自动启用，缺失项保留原因。切换地址或协议重新确认。筛选文本、嵌入、未知、不可用模型，离页清筛选。停用再启用后原有参数仍在，服务端权重、文件、运行状态未修改 | `domain/llm.rs` `lexift-ui/src/llm_settings.rs` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md) |
| T-17 | 按服务分组选择翻译模型，同时保存提供商和模型 | 保留原子选择与选项分开提交 | 打开选择器及搜索时零请求。失效项显示原因且不可选。切换模型后不隐式应用未保存参数。排队期间目录改变、写入失败时保留原有效项，重启读取真实状态 | `llm_settings/translation.rs` `domain/settings.rs` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md) |
| T-18 | 翻译选项含温度、Top-P、思考、流式及共用提示词 | 保留按服务及模型隔离，提示词可恢复及撤销 | 缺 {target_language}、超限、模型不支持时阻止提交，模型默认值在请求中省略。恢复后撤销仅恢复提示词。取消和 Esc 不保存。应用失败保留草稿，迟到成功不能关闭新弹窗 | `domain/llm.rs` `llm_settings/translation.rs` `features/settings-ergonomics.md` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md) |
| T-19 | 单模型检测和已启用模型批量检测 | 保留固定短测试和串行队列，批量先确认 | 冻结草稿地址、头、所选模型和已保存凭证。不得送入用户选区、历史或提示词。空列表、嵌入、部分超时、跳过、继续、取消、离页和重复开始均测试。显示实际耗时及受控错误，不写目录或翻译选择 | `llm_settings/detection.rs` `features/llm-providers.md` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-20 | 查看、隐藏、复制、编辑、保存、删除密钥。DeepSeek 另有环境凭证行为 | 保留系统凭证功能，隔离新版引用与明确配置的进程级来源 | 只用隔离假密钥验证。查看或编辑失焦、换服务、取消或关闭即失效。复制带历史排除标记，过期复制不写。删除默认取消、确认只操作当前凭证。不读取旧版 .env，不自动复用旧标识或删除环境值 | `llm_credentials.rs` `features/llm-providers.md` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |
| T-21 | 自定义请求头值和 API 密钥不入 TOML，配置与凭证回滚 | 保留事务、校验和恢复 | 重名（含大小写差异）、换行、连接管理头、双认证分别拒绝。依次注入多头中途失败、凭证服务不可用、配置写失败与重试。旧引用和旧值可用，草稿与正式值分离，错误、数据库、配置和日志无密钥或原文 | `domain/llm.rs` `llm_credentials.rs` `lexift-config/src/schema.rs` | [自动化通过](../m8-results.md)、[原生通过](../m8-results.md)、[环境未覆盖](../m8-results.md) |

## 证据边界

旧源码存在其他服务命名文件，但有效 ProviderConfig 只有上列四项。语言栏中央交换图标没有交换回调，不能据此宣称已有该功能。服务管理历史中的行内测试、目录移除菜单已被后续交互替代。历史 LM Studio 实测不能代表其他服务或本次真实网络。回环协议夹具不证明实际译文质量。

2026-12-26，[真实服务回执](../m8-results.md)补充 T-08、T-11 和 T-13。按授权在当前凭据对应的 DeepL 服务上完成英中两个方向，并在 DeepSeek Flash 非思考模式完成两次模型目录核对与两次流式翻译。未读取其他账户，未遍历服务档位、全部语对、模型或思考模式。保留这些行的环境未覆盖标记。T-10 的本地实际运行时另验。
