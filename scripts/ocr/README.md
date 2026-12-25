# OCR 验证

[内核](../../crates/ocr/README.md)和[物理帧](../../crates/platform/src/freeze/mod.rs)分开验证。使用 Windows x64、PowerShell 7.4 以上、工作区 Rust 工具链。模型验收脚本还需要独立 Python 3.12、Pillow 11.3.0、微软雅黑和 Malgun Gothic。只有合成夹具生成器使用 Python，程序不调用 Python。

## 复现

在仓库根目录运行。示例变量指向只读旧版项目的纯推理代码和固定资源 ZIP。两项都允许指向单独复制的对应目录。不要使用用户配置、系统截图或私人资料作为测试输入。

```powershell
pwsh -NoProfile -File scripts/ocr/run.ps1 -Mode Unit
pwsh -NoProfile -File scripts/ocr/run.ps1 -Mode All -ArchiveDirectory $archives -Python $python -Cycles 200
pwsh -NoProfile -File scripts/ocr/reference.ps1 -Run $runId -LegacyOcr $referenceSource
```

`$archives` 对应旧项目的 `target/ocr-resources-v1`，两个文件的大小和 SHA256 必须匹配[基础](../../crates/ocr/src/assets.json)及[韩文](../../crates/ocr/src/korean-assets.json)清单。`$referenceSource` 对应 `crates/lexift-platform/src/ocr`。`$runId` 取 All 或 Accuracy 输出的 32 位运行标识。证据只写入 `target/m9/ocr/<运行标识>/`。每次新建运行目录，原有记录不会被覆盖。

| 模式 | 范围 |
| --- | --- |
| Unit | 常规 Release 测试、仅限回环的故障服务、独立的真实目录联接测试。默认运行。 |
| Models | 校验并导入两套固定归档，检查篡改、取消、透明白底、失效和重载，真实加载 DLL 后在另一独立进程完成删除。 |
| Accuracy | 51 张校准、57 张独立验收、12 种手动语言、同宽批次以及六组布局。 |
| Seams | 在分块界限上下复核六种重复行版式、4,000 万像素稀疏长页、运行中取消、延迟释放和重试。 |
| Performance | 8 次双模型加载与释放、句柄、CPU、工作集、提交内存、4,000 万像素边界。 |
| Stress | 均衡交替检查推理线程策略，再做 50 次模型加载和释放。可用 `-Cycles 200` 延长。 |
| Cold | 冷校验串行对照，两个资源状态、九种输入组合按顺序轮换，共 162 轮。 |
| Endurance | 同一进程 1,000 次加载、热读和分步释放。单独运行，逐轮写出计数。 |
| Public | 从[固定公开地址](https://github.com/lizhenisu/lexift/releases/tag/ocr-v1)下载两套 ZIP，验证逐文件大小和摘要、启用以及独立移除。会访问网络。 |
| All | 上述各项顺序运行。 |

`reference.ps1` 固定旧版识别、检测、模型策略、分块逻辑、校准与资源清单的源文件摘要。它在新工作树的忽略目录里构建独立 Release 比较器，加入必要的纯数据类型适配。新旧进程读取同一组受控模型和合成图。比较器不启动旧版应用，不引用旧版工作区构建目录中的程序。统计来自[同一计量代码](../../crates/ocr/src/acceptance/metrics.rs)，不记录识别正文。

### 冻结层

```powershell
pwsh -NoProfile -File scripts/ocr/freeze.ps1
pwsh -NoProfile -File scripts/ocr/freeze.ps1 -Desktop
```

第一条只构建。第二条需要独占桌面，短暂显示不透明全屏色卡。专用 `native-tests` 构建禁止使用系统桌面 DC。授权一次受控 PID 和精确窗口句柄列表后，逐个核对进程仍存活、窗口属于该进程、非透明、完整覆盖相应屏幕且没有上层窗口遮挡。核验通过后只从夹具窗口的客户端 DC 取得物理像素，按实际颜色和坐标独立比对每个像素以及中心裁剪结果。夹具主动遮挡、句柄失效和未授权都必须拒绝。无截图落盘。

### 应用端的双屏文字输入

`source-check.ps1` 不加参数仅构建，`-Desktop` 会独占桌面，启动两个自建色卡并在独立进程内经授权读取对应客户端。检查每块屏幕白色标签外的背景颜色、标签内明暗像素以及三次分别切换至 120、96、120 DPI 的前台身份。该检查不代替 GPUI 应用的 OCR 逐字比对。

在有独占权的集成脚本里，先构建 `freeze.ps1`，再按下面的方式取得受控来源。通过应用的 `--test-ocr-source` 参数传递 `$source.Argument`。测试应用需用该 PID 初始化功能快捷键测试来源并以 `freeze::restrict_desktop_for_test` 注册对应的一组窗口。

```powershell
. ./scripts/ocr/source.ps1
$source = Start-OcrSource -Dpi 120
try {
    $origin = $source.Current.TextRect
    # 在应用完成快捷键注册和受控桌面授权后，由集成脚本执行所测动作。
    Set-OcrSourceForeground $source -Dpi 96
} finally {
    Stop-OcrSource $source
}
```

`Pid` 和 `Foreground` 是受控来源的进程和当前活动窗口标识。`Displays` 给出两屏的 `Hwnd`、`Dpi`、`X`、`Y`、`Width`、`Height` 以及背景 `Color`。颜色采用 `#RRGGBB`，`TextRect` 包含物理像素下的绝对 X、Y、Width、Height。`Current` 随前台请求更新。合成短句见 `$source.Text`。来源不注册快捷键。它仅处理脚本控制管道的激活和退出请求，管道关闭时停止。正常场景不要记录控制管道内容。

## 证据与局限

以下标识均位于 `target/m9/ocr/`，时间戳为 UTC。日志只包含测试类别、时间、计数和状态。校准标签和生成的图像只在受控临时目录中。

| 标识 | 观察 |
| --- | --- |
| `daf7b151f76b4c61a92b4ef8b74dc649` 和 `564975f8dbc043a4832df80129a60492` | 初次加载模型时测试进程异常结束，再现退出码 0xc0000005。ort rc.10 的环境日志配置将可移动 Rust 对象地址交给原生层，改为无上下文静态回调。 |
| `e8d95426bc36478c828ea09bafed5609` | 相同归档和夹具复测成功。 |
| `87595781e86744dcb45445618ea1fb8c` | 比较脚本中的 LF 标签被 Windows 文本写入转换为 CRLF，测量多计换行差异。生成器已固定 LF。 |
| `329897fbbe7d4601bbad46dcb5173d11` | 修正换行后，旧版和重构版均在重复短语图中发生 20 个编辑差异。21 行被扩展成 39 个词框，部分边缘切进相邻文字。 |
| `8ed2fc694a9843dc8a594d7d8cf6cbc2` | 其余阶段通过，公网验证出现一次 Network，完整运行按失败记录。 |
| `914f4b2aaf1549ffafcc5cea6370670c` | 同一公开源单独重试通过。 |
| `b28d75aabced49a58b413fbf97fc3d49` | 修正同行邻框上下文后，重复短语 21 行全数保留，20 个编辑差异降为 0。其余 5 组布局也逐字一致。 |
| `cf542e69ad964ea981bd34532907dc48` | 24 项常规 Release，以及目录联接、真实模型、跨进程退役、独立语料、性能与公开下载 6 个专项通过。同机旧引擎对照也已运行。 |
| `45623f7010f343c9a78fd939fad7669f` | 线程自旋与阻塞等待的初次对照。自旋模式在短任务时延上有优势，但最后一次推理后的四段 500 毫秒中，进程仍用了 62.5 毫秒 CPU 时间。 |
| `52de6b44ae9e4ea48e008611ef819cb7` | 最终 All，24 项常规与 7 项单独启动的专项均通过，含 200 轮退役和真实公网下载。同机旧版逐例对照通过。以下最终读数取自本次运行。 |

冻结夹具第一轮 `freeze-20261214T151427.6819527Z` 的冷启动 GDI 计数由 0 增至 2。改用独立最小窗口初始化 GDI 后，要求每轮前后计数严格相等。使用全屏预热时，`151443.4743347Z` 和 `151450.4370748Z` 都因检测到遮挡而拒绝取帧。保留原遮挡检查，缩小预热窗后 `freeze-20261214T151458.6751788Z`、`freeze-20261214T151503.9645808Z` 均通过。两块屏幕为 2560×1440 的 120 DPI 和 1920×1080 的 96 DPI。各十轮帧捕获中位数为 27.2 和 30.2 毫秒。测试窗口在场时 GDI/USER 为 2/4，关闭后回到热身值 2/1。夹具不涉及真实用户屏幕、其他进程的画面或正式程序的遮罩渲染。

跨进程色卡证据为 `source-20261214T154206.4511223Z` 和 `source-20261214T154214.9220870Z`。每次都按 120、96、120 DPI 顺序切换前台，逐屏校验背景和白卡，分别读到 2,620 和 1,587 个深色字形像素。新增来源后原色卡夹具也在 `freeze-20261214T154212.9293529Z` 再次通过。

### 同机准确率

校准和验收分别使用独立标签文件。51 张校准图重建的两个单调概率表和门限与已固定参数相符。验收 57 张，独立字符数 1,092。表中字符错误率按编辑距离总和除以标签字符总和计算。子集之间存在交叉。

| 受控集 | 图数 | 编辑差异 / 字符数 | 错误率 |
| --- | ---: | ---: | ---: |
| 新旧完整识别链路，各自 | 57 | 8 / 1092 | 0.73% |
| 直接行候选 | 57 | 2 / 1092 | 0.18% |
| 混排 | 12 | 8 / 168 | 4.76% |
| 含韩文混排 | 9 | 8 / 111 | 7.21% |
| 无空格中韩 | 3 | 0 / 27 | 0% |
| 最多三个字符 | 9 | 0 / 18 | 0% |
| 标点 | 3 | 0 / 6 | 0% |
| 22 像素模糊 / 24 像素 / 34 像素 | 各 19 | 2 / 364、4 / 364、2 / 364 | 0.55%、1.10%、0.55% |

六组额外布局分别重载一次、热运行五次，记录热轮中位数。旧引擎直接使用本地模型，Next 包含目录指纹检查。单进程依次测量，未独占整个系统负载，单次差异不宜外推到所有机器。

| 布局 | 旧引擎毫秒 | Next 毫秒 | 旧 / 新编辑差异 |
| --- | ---: | ---: | ---: |
| 1 行 | 16.9 | 16.3 | 0 / 0 |
| 10 行 | 127.4 | 138.3 | 0 / 0 |
| 28 行 | 421.2 | 408.7 | 0 / 0 |
| 长短混排 | 224.3 | 229.3 | 0 / 0 |
| 46 行纵图 | 665.6 | 665.8 | 0 / 0 |
| 21 行重复短语 | 477.2 | 423.1 | 20 / 0 |

本轮资源完整复核 34.12 毫秒，指纹命中均值 0.392 毫秒。8 轮手动释放后进程句柄保持 159，私有字节由 15.1 MiB 到 16.6 MiB。运行库仍保留在进程中。4,000 万像素白底图 412.3 毫秒返回空文字，峰值提交约 433.1 MiB，峰值工作集约 409.7 MiB。超过边界返回 TooLarge。两秒短时静置中进程 CPU 时间增量为零。

此前测试依据 [ONNX Runtime 1.22 线程控制](https://github.com/microsoft/onnxruntime/blob/v1.22.0/onnxruntime/core/session/inference_session.cc#L2372-L2391) 请求在 Run 结束后停止自旋。两组创建时都不允许自旋，交替比较启用和禁用会话停止控制时，四种版式各自的两组中位数相差不足 1%，两组的四段 500 毫秒空闲期内均未测到进程 CPU 时间增加。

另一个独立进程先做线程对照，再连续 200 次创建、识别、释放。每轮释放后句柄均为 159，按每 20 轮分组，私有内存中位数从 34.8 MiB 增至 51.2 MiB。第 61–80 轮为 49.2 MiB，第 101–120 轮为 49.4 MiB。后段仍有小幅增长，不能据此认定长期不再增长。首次加载后保留进程级运行库。本测试没有主动裁剪进程工作集。

未覆盖宿主两分钟自动释放、空环境运行库安装、正式安装包、翻译与截图入口、用户实际资料、手写、任意字体与复杂版式。磁盘不足采用失败写入器注入。没有填满真实磁盘。

## 长图与质量复核

执行 `-Mode Seams` 或 `-Mode All` 会读取同一合成排版的首行构造内存图。高度依次为 960、961、1728、1729、1800、2497。相同文字分别穿过裁切线、落在重叠区域内部和最后一块。逐字符比对行数和换行。1,000 × 40,000 的整图保留五行，单独运行取消与重试。39,999,999 像素只检查输入切片，40,000,001 像素使用足量数据校验拒绝。三个结果 `seam-lines.json`、`seam-maximum.json`、`seam-cancel.json` 只含几何、计数、时间、结果和进程采样。峰值为该次进程峰值，包含模型、输入图和运行库。

在同一运行目录完成 `Accuracy` 和旧版 `reference.ps1` 后，可运行以下离线检查。

```powershell
python -I -B scripts/ocr/quality.py $runId
python -I -B scripts/ocr/quality.py $runId --expect $inputsSha256 --json
python -I -B scripts/ocr/test_quality.py $runId -v
```

[验收复核](quality.py)对照已核对的旧版源码、固定图集、标签和指标定义，按单例回执重算完整算法及独立候选的差异。摘要用来复查同一次运行，包含计时信息，不用于混同比较不同轮。模糊和字号在原 22 px 层同时改变，不能单独归因。空白页、重复行与独立 57 张验收分别统计。测试脚本通过内存副本构造故障，原始记录保持只读。

### 构建和样本身份

`run.ps1` 从项目清单、锁文件、OCR 清单和 OCR 源目录中每个文件的相对名称及 SHA256 计算输入摘要。把摘要作为测试编译期环境变量，指定独立的 `target/m9/review-build`，只接受 Cargo 本轮返回的唯一受控测试程序。先执行独立的 `acceptance::build_identity`，核对运行编号、程序从自身文件读出的 SHA256 和编译期输入。所有测试前后重新核对文件和输入。普通发布程序不包含该测试入口。

每轮原始记录包含 `build.json`、`build_identity.log` 和各项目指定的报告。缺少身份回执的旧证据沿用原有来源说明，不能据此证明使用了新的源码。不要只因 Cargo 返回成功或程序路径相同就认定复制进来的源文件已经重编，尤其是保留源文件时间的复制操作。

## 混排单行的裁框对照

`Crops` 只使用本地摘要匹配的资源包。不要把用户的 OCR 目录或截图作为输入。两组各用新进程和单独的证据目录。`All` 不包含这项实验，以免试调时反复查看保留集。

```powershell
pwsh -NoProfile -File scripts/ocr/run.ps1 -Mode Crops -ArchiveDirectory $packages -Python $python
python -I -B scripts/ocr/crop_review.py $runId --split dev
python -I -B scripts/ocr/test_crop_review.py
```

开发组使用原校准集的 51 张单行和另写的 20 句各三种排版。确定方法后再用 `-ReviewSet` 与 `--split check` 跑原验收的 57 张单行及另一组 20 句。附加样本包含英语与韩语两种阅读顺序、汉字与韩语、无空白连写和单语对照。三种排版同时改变字号、留白、字体、颜色或模糊，不能把组间差值归因于其中一项。两组不改校准、原标签或原有质量判据。对照两个程序时在复核命令上追加 `--baseline $priorRunId`，要求相同分组、逐图摘要与顺序，逐张列出距离和去空白距离增减。

[原生诊断](../../crates/ocr/src/acceptance/crops.rs)按实际识别入口、整张图、不同行框分别记录字符编辑距离、去空白距离和类别数，不保留候选文本。裁框采用左闭右开坐标。另将每个单框分别推理，尝试直接连接、加空格或按程序几何规则重建。`matched` 仅表示几何重建与程序实际字符串相同，`exact` 表示与参考标签相同。独立单框和正式批量推理分开记录。不能用已知答案逐图挑选最好的候选。

[离线检查器](crop_review.py)核对原 114 张图、补充图集的编号、标签及每个像素文件的摘要、重复图像、坐标、字符类别、编辑距离边界以及每组原生测试回执。结果只适用于生成的单行样本。旧版横向对照、长图分块、取消、错误恢复和性能仍须分别执行。

## 算子线程对照

`-Mode Threads` 使用同一组本地归档与隔离 Python。它单独运行，不并入 `All`。至少需要 4 个可用处理器。按 [ONNX Runtime 的算子内线程配置](https://onnxruntime.ai/docs/performance/tune-performance/threading.html) 分别指定 2、3、4 个线程，保持推理外停止自旋的配置。依次执行全部六种排列。每组开始前释放模型，组内按相同顺序读六种页面和一张校准集英汉韩混排行。每个输入先读一次，再计 4 次热运行。每次逐字核对结果，记录的 CPU 时间来自测试进程。各形状的第一次运行只表示该组中第一次读此输入，不都包含重新载入模型。

```powershell
pwsh -NoProfile -File scripts/ocr/run.ps1 -Mode Threads -ArchiveDirectory $packages -Python $python
python -I -B scripts/ocr/threads.py $runId --host $expectedTestProgramSha256
python -I -B scripts/ocr/test_threads.py
```

[离线复算](threads.py)检查程序身份、原图与标签、轮换顺序、进程计数、空闲观察间隔与结果一致性。每形状每档各 24 个热样本，用最近秩计算 P95。比较时同时看 CPU 时间、空闲、退出和资源变化。线程数是模型会话的算子内配置，不代表同时受理多个识别请求。

### 区分允许自旋与运行结束停止自旋

此前 `Stress` 对照两种设置时，两组创建线程池时均禁止自旋，只有控制会话在推理结束时停止自旋的设置发生变化。两组的时间记录保留。它们不能用于判断推理过程中自旋的收益。

在依赖版本的 [线程池实现](https://github.com/microsoft/onnxruntime/blob/v1.22.0/include/onnxruntime/core/platform/EigenNonBlockingThreadPool.h#L1443-L1460)中，禁止自旋会将循环次数设为零。[会话实现](https://github.com/microsoft/onnxruntime/blob/v1.22.0/onnxruntime/core/session/inference_session.cc#L2371-L2440)则在运算开始和结束时调整线程池状态。现在两种实验都请求运算结束后停止自旋，`-Mode Threads` 禁止算子内线程自旋，`-Mode Spinning` 允许自旋。后一种报告应追加 `--active`。两组按相同顺序和检查规则运行，单独比较相同线程数的数据。每次推理后的 CPU 消耗以实际进程时钟为准，不能从配置推断。

## 长时间模型释放

先对本地已核定的两个资源压缩包运行 `-Mode Endurance`，再执行[独立复算](endurance.py)。`All` 沿用原有组合。保留单独的受控进程，使用生产线程策略和同一张固定单行夹具。每轮从重新校验资源开始，核对两个识别器均已加载，热读一次，只释放韩文识别器，检查基础识别器仍在，最后释放所有会话与校验缓存。两次识别均须逐字符合独立标签。进程级运行库的退出另测。

~~~powershell
python -I -B scripts/ocr/test_endurance.py
pwsh -NoProfile -File scripts/ocr/run.ps1 -Mode Endurance -ArchiveDirectory $packages -Python $python
python -I -B scripts/ocr/endurance.py $run --host $digest
~~~

[受控测试](../../crates/ocr/src/acceptance/performance.rs)逐行输出，不随轮数保留采样列表。报告分别列出十个百轮区间的中位数、后五百轮的斜率和最后一百轮的范围。比较进程 CPU、句柄、私有内存和工作集。释放后句柄不得超过首轮加一，时间、工作集变化和真实应用空闲证据单独分析。该过程不测试屏幕取图或联网服务。

## 校验和会话重载对照

独立运行一次 `-Mode Cold`。真实两包由已核定的本地归档安装到当前案例，先做一次双识别器预热。以下测量不含文件系统冷启动或进程首次装入运行库的成本。每轮先释放会话和检查缓存，按一、二、三个工作线程的六种顺序轮换，调用资源检查、识别、缓存复查和热识别。只在受控目录中移除韩文扩展后，再跑基础包。两种状态各自完整计算，不能合并韩文扩展与单包的统计量。

~~~powershell
python -I -B scripts/ocr/test_cold.py
pwsh -NoProfile -File scripts/ocr/run.ps1 -Mode Cold -ArchiveDirectory $packages -Python $python
python -I -B scripts/ocr/cold.py $run --host $digest
~~~

[受控测量](../../crates/ocr/src/acceptance/cold.rs)对照单行、十行、28 行、长短混排，双包还须按启用韩文的策略复核单行。单次运行共 162 轮，每轮两次识别都核对已固定的期望文本。计时中资源校验与加载后首识别分开记录，另列两段合计和热读。进程 CPU 和内存另测，不作线程百分比推算。[复核脚本](cold.py)独立验证试验顺序、连续计数、程序身份、资源峰值和退出状态。只有六个样本时 P95 等于样本最大值，不能当作长时间运行的分位数。该对照不提供联网或实际屏幕截图的证据。

每种资源状态还需核对一次未指定试验配置时的实际工作线程数，连续查询相同文件应不再派发。仅对引入默认策略前的历史对照可用 `--trials-only`，结果中的 `defaults` 为空，不能用作默认行为的证据。比较中按相同版式与同一轮次成对计算，保留较慢的样本。单包最多需要两个线程，三线程额度下仍只使用两个。CPU 的原始计数单位为 100 ns，仅在全组均有测量时汇总。

## 区分存活分配、原生堆和进程驻留

需要 Windows x64、Release 工具链、已核准的两个模型包以及带 Pillow 的隔离 Python。以此前运行 `-Mode Endurance` 的 32 位案例号作为 $fixture。只从这个目录取已校验语料中的一张固定图和两个原始包。它们在新建私有目录中重新校验与安装。没有网络请求和用户文件选择。每次运行只测一类操作，使用 1,000 轮，调试可显式指定 `--rounds 100`。

~~~powershell
python -I -B scripts/ocr/test_heap.py
rustfmt --edition 2024 --check scripts/ocr/heap_probe.rs
& $python -I -B scripts/ocr/heap.py run $fixture verify
& $python -I -B scripts/ocr/heap.py run $fixture reuse
& $python -I -B scripts/ocr/heap.py run $fixture reload
python -I -B scripts/ocr/heap.py check $case --binary $sha
~~~

每次启动[测量程序](heap.py)后保存新案例号及程序摘要，用于最后一条命令。程序核对受控源码、编译参数、输入和运行结果。重放只读取固定结构的本机证据，核对程序和有效负载，不能证明旧二进制仍对应现有源码。结论须和具体程序摘要一起使用。原始目录保留在 target/m9/ocr 下，不提交到 Git。

[独立进程](heap_probe.rs)使用正常 OCR 库，仅平台诊断启用 native-tests。校验模式每轮检查两份资源并释放缓存。复用模式连续持有会话，每轮两次识别。重载模式每轮两次识别后先清掉扩展，再清掉剩余会话与缓存。另可用 `base` 只执行普通自动识别，或 `extend` 每轮只释放韩文识别器。每次有文字的结果都必须逐字等于合成标签。全部进行最后一次释放，销毁引擎后在 0、2、15、45、75、105 和 135 秒读取本进程。这五种模式均不主动回收系统堆。

存活字节只统计 [Rust 全局分配器](../../crates/platform/src/allocation.rs)可见的请求，原生默认堆的使用、提交、保留与进程的三种已提交区域由[系统接口](../../crates/platform/src/windows/memory_report.rs)分别测量。不同指标存在重合，不能相加。另报私有字节、工作集、句柄及用户和内核时间。任一堆或内存布局摘要缺失时整个对应系列不出汇总，报告缺测数，保留原始轨迹。每组十段中位数和后半段线性斜率只描述该次轨迹。该测量的分配计数有额外开销，不作为产品响应时间或 UI 资源的证据。

额外诊断模式 `hint` 完整重现重载模式和 135 秒自然静置。最后一次原始采样结束后才使用 [HeapOptimizeResources](https://learn.microsoft.com/windows/win32/api/heapapi/nf-heapapi-heapsetinformation)，提交[当前版本结构](https://learn.microsoft.com/windows/win32/api/winnt/ns-winnt-heap_optimize_resources_information)，只指向本诊断进程的默认堆。请求一次，记录耗时和随后 0、2、15 秒各自的采样，不能用于替换此前的自然静置记录。系统可能回收部分空闲内存，不保证回收量。没有裁剪工作集。这个测试不会给产品开启新的内存策略。
