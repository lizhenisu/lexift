# 翻译服务离线验证

在工作树根目录使用 PowerShell 7.4+。入口执行格式检查、严格 Clippy、单元测试和 HTTP 集成测试。加上 Release 选项后使用相同夹具重跑优化构建。整个套件不需要真实服务账户、用户配置、模型、API 密钥或管理员权限。

~~~powershell
pwsh -NoProfile -File scripts/translation-service/run.ps1 -Release -Jobs 4
~~~

## 证据范围

- [服务实现](../../crates/translation/src/lib.rs)仅接收调用方传入的配置目录。Store::isolated 在进程内使用有界临时凭证库，克隆可共享，重新创建不会读取系统凭据或环境变量。只允许数字 IPv4/IPv6 回环地址。DeepL 的隔离端口只能通过 with_deepl_fixture 指定，使用 127.0.0.1，正式 Store 拒绝夹具端口。测试夹具只使用临时目录和随机合成值。
- [回环集成测试](../../crates/translation/tests/service.rs)直接解析真实 HTTP 请求。检查 DeepL 用量与翻译分离、自动源和地区目标码、非成功状态映射、重定向拒绝、无自动重试、过大或中断的响应、取消。三种模型服务各自覆盖原生、Chat Completions、Responses 端点、流式与非流式消息。对照[四类模型及设置验收项](../../.agents/work/parity/03-translation.md)的 T-08 至 T-21。
- [协议测试](../../crates/translation/src/client/tests.rs)使用单字节切分，验证 UTF-8、换行和空白，拒绝截断、工具调用、拒答、结果不一致与非助手消息。实际回环套件按块写入，TCP 接收端可合并分片。固定短句的模型检测不发送选区、用户提示词或历史。批次串行，单项失败继续，取消后停止下一项。
- [Windows 证书测试](../../crates/translation/tests/certificate.rs)按需启动 [一次性回环 TLS 服务](untrusted.ps1)。证书及私钥仅存于进程内存。服务无用户数据，不写入信任库。Windows SChannel 须在发送任何 HTTP 字节前拒绝未受信任的证书。
- [存储测试](../../crates/translation/src/store/tests.rs)使用真实临时文件，覆盖 Windows 文件锁、损坏或未来配置、并发冲突、模型停用和恢复、旧目录结果、两阶段凭据故障。凭据服务使用内存替身注入读写和删除失败。[恢复测试](../../crates/translation/src/store/tests/recovery.rs)在配置替换前后中断事务，用新 Store 与同一个临时凭据库重开，验证锁文件篡改、跨目录移植、凭证丢失、冲突和清理重试。它不模拟真实断电的硬件持久性。
- 未覆盖真实模型的译文质量、在线额度和网络策略、真实用户凭证或旧版存储。UI、原生选区和历史排除复制分别验收。此脚本不启动桌面应用。

## 调用与安全边界

Store 和 Client 都可克隆，调用方应复用同一实例，在有界工作线程上执行同步 API。Client 构造时不启动线程，实际请求使用按需创建的当前线程运行时，每个共享 Client 最多四项并发，超过上限直接返回 Busy。连接、目录、生成分别限制在 5、10、120 秒，DeepL 翻译最长 20 秒。禁用隐式 HTTP 重试和重定向。隔离、回环及本地模型服务绕过系统代理。远程地址携带密钥或自定义头时须使用 HTTPS。响应总量上限为 8 MiB，单次发现最多 256 个模型，持久目录最多 1536 项，TOML 最多 2 MiB。

prepare 和 prepare_connection 固定本轮配置、认证及请求头，服务停用或版本冲突时拒绝创建新请求。取消信号可中断正在等待的 HTTP 操作。增量回调只携带新增内容，窗口层仍须核对窗口、会话和请求身份，最终返回成功才可复制为完整译文。自动认证的 DeepSeek 只有在显式打开设置、没有已保存引用并发起该服务的请求时才考虑 LEXIFT_NEXT_DEEPSEEK_API_KEY。旧变量和 .env 文件不参与解析，查看、复制或删除接口不返回环境来源的值。

DeepL 采用[官方认证与用量端点](https://developers.deepl.com/api-reference/usage-and-quota/check-usage-and-limits)和[翻译接口](https://developers.deepl.com/api-reference/translate/request-translation)。模型参数以[Ollama 聊天接口](https://docs.ollama.com/api/chat)、[LM Studio 原生聊天](https://lmstudio.ai/docs/developer/rest/chat)、[DeepSeek 模型目录](https://api-docs.deepseek.com/api/list-models/)和[Chat Completions 的采样限制](https://api-docs.deepseek.com/api/create-chat-completion/)为核对依据。DeepSeek 默认保留旧版思考模式的采样限制，deepseek-v4-pro 单独处理，思考时禁用无效的 Top-P，非思考时可设 0.01 至 1。

## 凭据轮换与 M16 显式清除契约

默认卸载保留配置和凭据。显式清除已接入 [ProfileRemoval](../../crates/translation/src/store/removal.rs) 和[部署事务](../../crates/deploy/src/profile.rs)。[组件验证](../../.agents/work/deployment-results.md)与空白系统整包安装、升级和卸载分开记录。本套件没有执行卸载。

1. 只处理本版本经核验的 %LOCALAPPDATA%\LexiftNext。确认进程已退出，取得本版本的独占权，按安装事务的文件身份检查拒绝非本产品文件、重解析点和链接。不枚举凭据，不读取 %LOCALAPPDATA%\Lexift 或 %APPDATA%\Lexift，不匹配旧版 Lexift/ 路径。任何保留或升级流程都不得清除。
2. 在已经选择“同时删除数据”的前提下，共用[配置解析](../../crates/translation/src/store/file.rs)与[恢复逻辑](../../crates/translation/src/store/journal.rs)，先取得 translation.lock 的独占锁。正常空锁不含资料，启用、语言切换和首次打开不会写凭据。轮换时它只保存精确引用、变更前后文件 SHA256、版本和 HMAC-SHA256 验证码，最长 32 KiB。只有当前文件摘要、HMAC、引用作用域和活跃集合均正确时才能回收失效引用。出现篡改、版本不兼容、缺少验证密钥或冲突时原样保留并报告，禁止凭猜测继续。
3. [系统适配器](../../crates/platform/src/windows/credentials.rs)只接受 ServiceKey 并自动加 LexiftNext.Service.v1/。作用域是目录规范路径经 Windows 小写化和 UTF-8 编码后 SHA256 前 32 个小写十六进制字符，复用 scope 函数。仅取已验证 translation.toml 中的服务 key 和各协议 headers.reference。格式为 translation.<provider>.<key 或 header>.<作用域前 12 位><随机 24 位>。provider 仅允许 deepl、ollama、lmstudio、deepseek。禁止用 TOML 传入完整本机凭据名或按前缀批量操作。
4. 只有首次主动保存密钥或自定义头值才创建独立的 translation.recovery.<32 位作用域> 验证密钥。它不进入 TOML，在删除某项业务密钥后仍保留供同一配置未来轮换使用。待显式清除时先按上述精确引用回收本版本业务密钥，最后清除这个作用域的验证密钥。禁止修改进程或操作系统环境变量。若删除失败保留恢复所需的文件与引用，使后续重试能识别剩余项。
5. 凭证和文件的显式清除通过同一事务回滚。精确文件名为 translation.toml、translation.lock，锁文件只能在确认已清空并核对文件身份后退役。保留未知文件与其他应用资料，禁止递归清空。另行验证默认保留、显式清除、中途失败、重试、快照回滚和双方安装顺序，不以单元测试代替安装包共存结论。

## 连接协议与独立凭据测试

[请求核对](../../crates/translation/tests/provider_routes.rs)通过数字 IPv4、IPv6 回环地址发送合成输入，分别核对 LM Studio 原生和兼容协议的精确模型归属、同名但失效的实例、DeepSeek 非默认参数、重查身份时取消、流式结果与请求路径。没有真实服务或付费额度。IPv6 不可绑定须报告，不能当作该组通过。

[三项请求头回滚](../../crates/translation/src/store/tests/native_headers.rs)是独立的 Windows 测试，默认忽略。只在适合进行系统凭据合成测试的环境运行，使用下列完整选择器。严禁把命令扩大到所有忽略项。

```powershell
cargo test --release --locked --offline -p lexift-translation --lib -- --ignored --exact store::tests::native_headers::three_headers_recover_after_native_writes_retirement_and_sharing_denial --test-threads=1
```

客户端创建随机临时目录，只接受匹配本次作用域的三个合成请求头及恢复引用。将每个逻辑引用映射到新的随机测试目标，逐项核对所有权，不枚举凭据。中间操作的失败由代理注入，实际存取调用 WinCred。文件占用使用真实 Windows 共享锁。无论失败还是成功，均只删除本次创建且值仍吻合的测试项。重新打开 Store 验证旧值、重试验证新值及旧引用退役，最后逐一检查测试目标消失。

## 本机离线模型对照

使用本机已安装并验证签名的 Ollama。先在本仓库独立的 `target` 下准备只含 [qwen2.5:1.5b](https://ollama.com/library/qwen2.5:1.5b) 的原始 manifest 和五个 blob。按注册表原始布局放置，manifest 摘要为 `65EC06548149B04C096A120E4A6DA9D4017EA809C91734EA5631E89F96DDC57B`。脚本拒绝其他文件和链接。不可将用户的模型目录或个人主目录作为输入。权重不随产品分发。

1. 用 `cargo test --locked --offline --release -p lexift-translation --test local_model --no-run` 生成测试程序。记录本次程序的相对路径和 SHA256，测试文件必须在当前工作树的 target 下。
2. 运行 `pwsh -NoProfile -File scripts/translation-service/model.ps1 -ModelDirectory <模型根目录> -Binary <测试程序> -Sha256 <摘要> -Check`。校验通过后去掉 `-Check` 执行同一命令。服务进程使用独立的 HOME、模型目录和应用目录，按[本地模式](https://docs.ollama.com/faq)关闭云端，仅绑定随机回环端口，并核对监听进程和目录身份。结束时关闭本次子进程树和清除临时身份。
3. 运行 `python -I -B scripts/translation-service/quality.py <32位会话标识> --self-test`。仅验证当前版本的六份结果、服务退出和固定样本序列，输出摘要和需复核的用例标识。检验传输、取消和重试与译文质量分开。字面检查包含行结构、数字、单位、目标文字、关键词和标点。数值单位正确但顺序不同的情况单独列出，避免把语序变化误判为数值丢失。

在同一客户端、同一模型下只替换提示词，分别走[原生聊天](https://docs.ollama.com/api/chat)及两条兼容路径。首个请求包含模型载入，不能直接用它衡量正常生成延迟。本测试不访问真实服务账号，也不使用个人配置或用户文本。

### 多行翻译扩展对照

`-Experiment` 开启 `lines-v1`。不传该开关时保留原有两版、六份结果、204 次生成和原复算命令。新增[提示词候选](../../crates/translation/tests/local_model/experiment.rs)只用于独立临时配置。`legacy` 使用旧版模板，`current` 直接读取新建配置，`ordered` 强调逐行翻译，`layout` 强调版式和相邻句之间的换行。候选在读取输入前确定，所有用例共用同一模板。没有按样本、行数、语言、模型输出调整提示或改写译文。单行、空行和多行都作为一次完整用户消息发送。

先在工作树根目录进行离线检查。第一条检查[复算程序](quality.py)和合成记录。第二条运行 Rust 中的计分与存储用例以及[协议请求检查](../../crates/translation/tests/common/prompt_defaults.rs)，后者只访问受控回环夹具。实际模型测试继续保持忽略。

~~~powershell
python -I -B scripts/translation-service/test_quality.py
cargo test --release --offline --locked -j1 -p lexift-translation --test local_model --test service
~~~

按上节核验模型及本轮测试程序。`$model` 是专用模型目录，`$exe` 是本轮的 `local_model-*.exe`，`$hash` 是预先记录的 SHA256。每次调用分别检查退出状态。结束后用本轮输出的 32 位会话标识作为 `$stamp`。将复算结果保存在会话目录外，保留原始收据。

~~~powershell
pwsh -NoProfile -File scripts/translation-service/model.ps1 -ModelDirectory $model -Binary $exe -Sha256 $hash -Experiment -Check
pwsh -NoProfile -File scripts/translation-service/model.ps1 -ModelDirectory $model -Binary $exe -Sha256 $hash -Experiment
python -I -B scripts/translation-service/quality.py $stamp --experiment --self-test
~~~

每版都走 Ollama 原生、Chat Completions、Responses 三条路径。每个配置单独建库，每条路径共 98 次生成，整个实验 1176 次，串行运行，测试客户端最多运行一小时。每个样本分别选择简体中文或美国英语目标。每次生成只有一次客户端调用，模型目录查询另计。

| 记录 | 每个配置及路径的请求数 | 条件 |
| --- | ---: | --- |
| `automatic` | 48 | 先用新发现模型的原始配置。源语言自动识别，流式开启，不显式设置温度或 Top-P。按相同顺序跑两遍，均计分。 |
| `fixed` 主样本和留出集 | 48 | 明确选择中英源语言，温度为 0，先完整再流式交付。 |
| `fixed` 取消与恢复 | 2 | 首个非空增量后取消长请求，再按原测试发送独立短句，保持既有恢复标准。 |

`groups.original` 和 `groups.holdout` 分别统计原 16 组和[留出 8 组](../../crates/translation/tests/local_model/holdout.rs)。每条路径固定用同一顺序。`flagged` 仍按照原字面条件计数。`any_flag` 合并原判据及[逐行检查](../../crates/translation/tests/local_model/metrics.rs)，同一结果只统计一次。行数或空行位置失配计入 `layout`，跳过不能对齐的逐行检查。逐行检查关键词、目标文字、句末标点、含小数与版本的数值、数值和单位的配对、技术词大小写及出现次序。数值保留但语序变化单列到 `reordered`。单位词表及技术词规则只针对这套固定合成语料。

`against_current` 按相同协议、样本和运行位置对照新增与消失的提示项。`fixed` 中位置为流式布尔值，`automatic` 中为第 1 或 2 遍。`different` 在前者比较流式与完整结果，在后者比较两次采样。自动采样有波动，不应择优或按累计次数当作独立语义样本。更换提示前要分别复核两种参数、两个方向、主样本及留出集，检查换行改善时是否增加照抄、数量、单位、技术词或顺序问题。若根据本轮结果再改候选，需另备新的留出集。

正常结束（退出码 0、状态 `review`）只表明传输、收据和复算检查通过。结构、覆盖或身份检查失败时返回 1，不统计结果。结构完整但取消后的独立重试短句未通过质量要求时，输出 `failed` 诊断，列出 `recovery_failures` 并返回 2。该批试验判定失败，不把失败路径计入 `cancellation_and_retry`，不在失败基线上运行变异测试。报告保留模板与输入摘要、数量及判据结果，无法据此还原译文或确认全部语义。扩展实验不修改生产提示、用户文件或自动重试策略。

## 仅供明确获准的线上验收录入

此入口独立于应用、普通设置和自动测试。用途仅限为 DeepL 或 DeepSeek 暂存专用测试密钥。准备、打开、提交和取消都不联系服务。存入密钥不构成网络调用、扣费或读取凭据的授权。

```powershell
cargo build --offline --locked --release -p lexift-platform --example translation_keys
if ($LASTEXITCODE) { throw 'Entry build failed' }
$sha = (Get-FileHash -LiteralPath target/release/examples/translation_keys.exe).Hash
pwsh -NoProfile -NonInteractive -File scripts/translation-service/check-keys.ps1 -Sha256 $sha
if ($LASTEXITCODE) { throw 'Offline validation failed' }
pwsh -NoProfile -NonInteractive -File scripts/translation-service/prepare-keys.ps1 -Sha256 $sha
```

- 审查[入口](../../crates/platform/examples/translation_keys.rs)及[Windows 实现](../../crates/platform/examples/translation_keys/prompt.rs)。[准备工具](prepare-keys.ps1)在忽略的 `target/translation-keys` 下新建仅当前用户有权访问的随机子目录，按 SHA256 核对两份独立程序。旧目录保留原样。只打开已核对的本轮目录中的相应文件，切勿在聊天、脚本参数、文件或环境变量里输入密钥。
- `Lexift-Next-DeepL.exe` 和 `Lexift-Next-DeepSeek.exe` 使用[系统密码框](https://learn.microsoft.com/en-us/windows/win32/api/wincred/nf-wincred-creduipromptforcredentialsw)。服务名固定。只在密码框输入对应的专用 API 密钥，禁止使用个人账户密码。接受 8 至 240 个无空白的可打印 ASCII 字符。取消不写入。提交只更新当前批次、当前服务的通用凭据。同一程序重新打开使用新的临时对话框标识，未读取此前的密钥。
- [Windows 凭据管理器](https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw)中的目标使用 `LexiftNext.Verification.v1/` 前缀及本轮随机标识，不使用普通应用的命名空间。仅限本次登录会话，注销失效。拒绝保存时不回退到磁盘。**同一登录会话中的其他程序可能访问凭据。** 入口只处理用户直接输入的值，清零本地缓冲。程序不读取剪贴板，粘贴时仍应留意系统剪贴板历史与同步。
- [离线检查](check-keys.ps1)只对另外创建的全新目录使用[隐藏桌面探针](EntryProbe.cs)，检查输入掩码、只读字段、取消和合成值写入。测试只清除该探针当次生成的合成凭据，不接受人工录入目录或外部键名参数。不得在个人账户提示框自动填入任何信息。
- 线上测试前另行确认服务、DeepL Free 或 Pro、允许的请求数、字符或 token 上限。只使用约定的固定样本，限制到相应官方地址。任何失败和超时均计入配额，禁止自动重试。禁止输出用户密钥、请求头、服务响应正文或测试凭据目标。

## 受授权的线上样本

仅当操作者已明确同意服务、请求次数及额度，且使用上述本轮专用录入目录时，才可使用[线上执行器](approved.ps1)。正常测试和 `-Check` 不会运行它。普通安装程序没有此测试入口。

1. 执行 `cargo test --offline --release --locked -p lexift-translation --lib`。取得本轮单元测试可执行文件，核对路径和 SHA256，检查完整名称 `client::allowance::approved_online_translation` 被忽略。不得批量执行忽略的测试。
2. `-TestExecutable` 和 `-TestSha256` 绑定该单元测试程序，`-EntrySha256` 绑定已交给用户的离线入口。只在本地指定 `-Session` 对应的 32 位目录名。不要把真实密钥或配置值作为参数、脚本内容或环境变量。`-Authorized` 只用于已经获得的授权。
3. `-Service` 允许 DeepLAuto、DeepLFree、DeepLPro 或 DeepSeekFlash。翻译上限 `-Translations` 为 1 或 2，表示依次取固定英译中、中译英样本。DeepL 的 `-SourceCharacters` 需能覆盖选中的输入，最高 200。DeepLAuto 在内存中按[官方标识](https://developers.deepl.com/docs/getting-started/auth)选择对应地址，显式版本不符则拒绝。DeepSeek 的 `-ModelLists` 必须等于翻译次数，`-OutputTokens` 为每次输出上限 1 到 256，限制到 [Flash 流式非思考模式](https://api-docs.deepseek.com/api/create-chat-completion)。
4. 线上测试不接受外部文本或自定义服务地址，不读取产品配置。每轮每服务只开放一次，调用开始前原子新建空标记，拒绝重复执行。失败保留标记和汇总，不自动重试。回执只保留调用计数、合成输入字数、耗时、进度次数和固定判定，测试结果不可推算计费金额或完整翻译质量。

## LM Studio 的离线来宾验证

仅用于已同意第三方许可、已核实来源的测试副本。不得用个人主目录、个人 LM Studio、已有 API 服务或在线模型。运行时和权重不入库，不随应用打包。测试使用 [llmster](https://lmstudio.ai/docs/developer/core/headless)，程序和权重的固定身份见[验证记录](../../.agents/work/m8-results.md)。

- [专用来宾](../coexist/guest/README.md)只在干净关机检查点启动。U 单独制作只读介质，与安装器测试及真实密钥完全分开。固定版本无网络、无映射盘、来宾服务和增强会话禁用、普通本地测试账户。运行脚本前后核对 ISO 和文件身份，每次都关机并恢复检查点。
- 介质只包含两份已核对的工具压缩包、`target/llmster.zip`、`target/qwen2.5-1.5b-instruct-q4_k_m.gguf`、`target/local-model.exe`、[来宾控制](guest-lm.ps1)、[结果检查](lm_results.py)及受控启动与清单文件。测试程序从 `cargo test --no-run --release --locked --offline --target x86_64-pc-windows-msvc -p lexift-translation --test studio_guest` 的唯一产物复制。与[打包标志](../../packaging/windows/build-flags.ps1)一致，使用静态 CRT 和构建路径映射。普通程序、其他单测和线上验收程序不能代用。
- 仅在隔离来宾内，启动已核对的守护程序，通过 [lms import --copy](https://lmstudio.ai/docs/cli/local-models/import) 导入原有权重。[载入](https://lmstudio.ai/docs/cli/local-models/load)限制为 CPU 和 2048 上下文。只允许 [127.0.0.1 上的监听](https://lmstudio.ai/docs/cli/serve/server-start)，核对进程会话及程序摘要。准确的原生模型键和已载入实例约束兼容接口，不能按展示名称猜测。
- [来宾测试](../../crates/translation/tests/studio_guest.rs)使用与 Ollama 相同的[语料](../../crates/translation/tests/local_model/corpus.rs)前八项。原生、Chat Completions 与 Responses 分别按流式、非流式各运行 8 项，再各取消一项、恢复一项。检查 3 份选择与身份确认、48 份生成、3 次取消、3 次恢复、3 个完成标志。结果只保存质量指标、交付、时间及类别，分开报告接口完整性和模型输出命中数。未运行时不得按离线检查推断这些动作成功。
- 在宿主使用 `python -I -B scripts/translation-service/test_lm_results.py`、`python -I -B scripts/translation-service/test_quality.py` 检查证据格式、内容错误与共享样本。不得在宿主启动 U、加载本轮运行时或对个人服务发送请求。
