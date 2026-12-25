# 框选翻译原生链路

先运行 [本地识别与冻结底图验证](../ocr/README.md) 生成两套已校验的压缩包和 `target/platform-check/release/examples/freeze.exe`。本脚本只在明确的隔离身份下操作自己的窗口。请勿与其它操作键鼠、全屏或窗口顺序的验证同时运行。

```powershell
cargo build -p lexift-next --bin lexift-next --locked --features native-tests --release
$packages = 'target/m9/ocr/<校验批次>/packages'
$binary = 'target/release/lexift-next.exe'
pwsh -NoProfile -File scripts/recognition/run.ps1 -Binary $binary -Archives $packages -Check
pwsh -NoProfile -File scripts/recognition/run.ps1 -Binary $binary -Archives $packages -FirstUse -Language zh -Cycles 8
pwsh -NoProfile -File scripts/recognition/run.ps1 -Binary $binary -Archives $packages -Idle -Language en -Cycles 130
```

`-SetupOnly` 仅测缺包、停用和热键。使用已验证的合成源激活窗口，拒绝授予抓屏权限。完整测试重启进程后才以进程和窗口身份授权读取两块自建、完全不透明的色卡。100% 与 125% 屏幕应水平相邻。翻译目标为本机受控回环端点。复制写入隔离目录的摘要，不读写用户剪贴板。输出在 `target/m9/recognition/<UTC>`。框选计时从按键起算，直到两个窗口在预期屏上可见。拖动至显示计时包括脚本的按住、移动和等待，不表示模型本身耗时。测试阶段的失败和复测见 [M9 记录](../../.agents/work/m9-results.md)。

## OCR 输入像素和取消后的迟到结果

以下增量验证单独运行，不与 `-FirstUse`、`-Cycles`、`-Idle`、`-SetupOnly` 或 `-Check` 组合。沿用上面的模型包和 `freeze.exe`。只允许含 `ocr-region-proof` 的 Windows 原生测试版本、全新隔离身份、两个自有全屏色卡 HWND 及受控回环端点。若构建目录中的程序有硬链接，先按现有规范复制到 `target` 下的独立文件。每次启动自动创建新的时间戳目录，不覆盖前一次结果。

```powershell
python -I -B scripts/recognition/audit.py --check
foreach ($language in 'zh','en') {
    foreach ($case in 'Seam','Gap') {
        pwsh -NoProfile -File scripts/recognition/run.ps1 -Binary $binary -Archives $packages -Language $language -RegionAudit $case
    }
    foreach ($dpi in 96,120) {
        pwsh -NoProfile -File scripts/recognition/run.ps1 -Binary $binary -Archives $packages -Language $language -RegionAudit Late -AuditDpi $dpi
    }
}
```

- `Seam` 在两块色卡之间正反各拖一次，检查 379 × 113 个物理像素。每次在遮罩打开后反转两张卡的颜色，锁定的底图应保持首次冻结时的颜色。两个方向的起始颜色不同，能区分上次缓存和重新采样。
- `Gap` 选择两屏相邻且一侧起点或终点相差至少 48 像素的边角。矩形为 160 × 112，其中 80 × 40 位于无屏幕的区域。起点、终点和拖动途经点都必须位于自有色卡内。两项均支持上下布局，对应宽高转置。没有符合条件的物理布局时，记录 `audit-topology-unavailable` 和 `not-covered`，进程返回非零。是否实际覆盖负坐标以汇总的 `negative` 为准。
- 两项仅在裁剪尺寸和颜色白名单通过后，才对模型入口即将使用的同一份 RGBA 字节编码 PNG。独立解码逐像素检查两侧颜色、透明度与边界。OCR 纸面空隙必须为不透明纯白。空白结果必须显示对应语言的无文字反馈，翻译请求数为零。
- `Late` 使用色卡中的固定文字。模型产生正确答案后才短暂延后返回，每次最多等待 15 秒，保留原任务名额和取消标记。第一轮再次按 Alt+T，第二轮关闭识别进度窗。第二份旧结果在第三轮已取得有效答案且进度窗仍可见时返回。两次过期返回后各观察至少 450 毫秒，检查原前台、窗口归属及零请求。第三份有效结果放行后只能出现一个被动翻译窗口及一笔摘要、源语言、目标语言和状态码均匹配的请求。此项不导出文字图，也不读写剪贴板。

脚本在应用和回环服务退出后自动核对输入及事件流。单独复核已完成的批次时指定原测试程序的 SHA256 及原时间戳。

```powershell
$digest=(Get-FileHash -LiteralPath $binary).Hash
python -I -B scripts/recognition/audit.py --verify '<UTC>' $digest
```

`--check` 只运行内存中的正负对照。Windows 原生结果还须有完整的 `result.json` 和 `verified.json`。这些增量场景不用于评价识别耗时，也不覆盖真实桌面或其它分辨率。

## 连续识别、空闲回收和重载

在独占测试桌面使用[专用流程](retirement.ps1)。需先核对本轮受控应用和色卡程序的 SHA256。沿用上面的包路径。不要使用日常账户中的应用或模型。本次不触发复制。

~~~powershell
python -I -B scripts/recognition/test_retirement.py
pwsh -NoProfile -File scripts/recognition/run.ps1 -Binary $binary -Archives $packages -Retirement -AppSha256 $hostDigest -SourceSha256 $cardDigest -Language zh
python -I -B scripts/recognition/retirement.py --verify $stamp $hostDigest $cardDigest
~~~

同一进程在 120 DPI 框选固定字形并关闭结果，至少等 18 秒，再在 96 DPI 重复。拖动开始、结果就绪与关闭分别计时。第二次识别必须延后第一次的回收期限。自第二次开始拖动 120 秒后至少还观察一次未释放，随后在结果就绪 130 秒以内收到同进程的标记。记录最后一次未出现和首次出现的时间。等待期间收起两个测试窗口，若外部输入有变化则中止。释放后至少再等 3 秒，在原 120 DPI 来源重新识别。三次均须由实际 OCR 提供预期内容，回环服务只收到对应的三次正确请求。

[独立核验](retirement.py)复算三个交互的时间、主进程身份、期限及 14 组资源观察。进程 CPU 是 Windows 累积的 100 ns 时间单位，空闲差值来自第二轮关闭后约第 5 和 110 秒。未出现 GPU 实例时保留空值。标记表明宿主的回收操作已返回，卸载进程级 DLL、每个原生对象的寿命以及推理内部的模型复用另行验证。结果时间包含拖动手势、翻译和观察，不视为纯推理耗时。保留原始 `target/m9/recognition/<UTC>` 目录，只有实际退出且最终复算通过才可入账。

## 默认堆的隔离对照

仅在上面的 -Retirement 命令上另加 `-HeapTrial Observe` 或 `-HeapTrial Offer`。两组使用相同的测试构建，分别启动新的应用和色卡进程。无此选项时保持原协议。受控版在实际 OCR 会话回收操作返回后才从同一工作线程读取当前进程默认堆与已提交区域。Observe 连续观察两次，Offer 在中间向 [Windows](https://learn.microsoft.com/windows/win32/api/heapapi/nf-heapapi-heapsetinformation) 请求一次仅针对当前进程默认堆的缓存回收。时间单位为纳秒。两种方式均不新增工作集处理或轮询，不改动正式程序，不能在同一配置内重试提示。

确认 setup.json、heap.json、retirement.json 和应用程序 SHA256 一致，核对原有覆盖范围与控制器的进程外读数。每个样本的前一组是默认堆使用、提交、保留字节，后一组是整个进程中私有、映射、映像的已提交字节。缺失或不完整数据一律拒绝。不能从 HeapSummary 单独推断实际回收量。确认模型释放后仍需重新识别并核对实际请求，位置见[工作记录](../../.agents/work/m9-results.md)。
