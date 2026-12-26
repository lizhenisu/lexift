# 截图与标注核心验收

两套核心只接收调用方提供的物理像素与几何数据。本目录不读取前台窗口、真实屏幕、剪贴板、用户文档、配置或历史。字体从系统目录按需解析，测试文案全部固定在代码中。

## 复测

在新版工作树根目录运行下列命令。合成输出验证需要 Windows、PowerShell 7.4 和 GDI+。CPU 对照测试请串行执行并避开其他构建。

~~~powershell
cargo fmt --check -p lexift-capture -p lexift-annotation
cargo clippy --locked -j 4 -p lexift-capture -p lexift-annotation --all-targets -- -D warnings
cargo test --locked -j 4 -p lexift-capture -p lexift-annotation
cargo test --release --locked -j 4 -p lexift-capture -p lexift-annotation
cargo test --release --offline --locked -j 2 -p lexift-annotation --lib -- --exact drawing::tests::long_drawing_preview_costs --ignored --test-threads=1 --nocapture
cargo test --release --offline --locked -j 2 -p lexift-annotation --lib -- --exact annotation_render::mosaic::tests::gaussian_release_cpu_timing --ignored --test-threads=1 --nocapture
pwsh -NoProfile -File scripts/capture-core/check.ps1
~~~

[合成夹具](../../crates/annotation/examples/render_fixtures.rs)通过 Release 代码生成像素并编码到 target/m10/decode-随机编号/。输出目录必须全新，文件按独占新建写入。检查脚本以系统 GDI+ 解码。PNG 每像素比对未编码直通道 RGBA，并另查拼接行序、颜色和透明边界。JPEG 检查尺寸、两侧纯色和镂空变白，允许有损编码产生少量色差。日志记录编号、输出摘要及本次 CPU 计时。原始像素只存在未跟踪测试目录。

| 夹具 | 物理输出 | 可独立复核的断言 |
| --- | --- | --- |
| plain.png | 320 × 180 | 负原点、96 与 120 DPI 的两张冻结帧在第 160 列接缝处颜色跳变，未做插值 |
| occluded.png | 320 × 180 | 前景遮挡区域透明且无隐藏底色，左右各一列边界像素不丢失 |
| occluded.jpg | 320 × 180 | 透明区域合成至白底，左右实色隔离 |
| decorated.png | 328 × 188 | 外扩 4 px、圆角、描边、指针，外接框中的标注跨过挖空处，孔洞内未标注部分透明 |
| triangle.png | 259 × 154 | 三边形舍入后含部分覆盖像素，角部全透明 |
| composite.png | 1920 × 1080 | 单屏负原点、矩形、椭圆、直箭头和高亮。与相同图像走两份重叠分区的结果逐像素比较，再独立解码全部 RGBA |
| scroll.png | 96 × 304 | 从四帧高度 160 px、偏移 0、48、96、144 的合成内容拼接，逐行逐像素核对 |

合成导出与长笔画测试输出每项的纳秒序列、预热次数、首个计入样本、中位数的两倍、P95 和最大值。[统计函数](../../crates/annotation/tests/support/timing.rs)对偶数长度取中间两个值的均值，对 P95 取从 1 起算的第 `ceil(0.95 × N)` 项。长笔画保留全部 240 次测量，批次中交错执行原算法和新算法。导出每组另预热一次。高斯对照另计连续三帧总耗时。CPU 计时均不包含真实屏幕刷新。

使用[复算程序](timing.py)从原始日志核对每组样本数量、预热、顺序、首个样本、最大值和中位数。排序后独立按扣除最高的整 5% 求 P95。保留计时精度以下的零样本。绘制日志放在 target/integration，参数是小写文件名，不含 .log。导出使用 check.ps1 输出的编号，另查七个独立解码结果。

~~~powershell
python -I -B scripts/capture-core/test_timing.py
python -I -B scripts/capture-core/timing.py $drawingLog
python -I -B scripts/capture-core/timing.py --export $id
~~~

## 调用契约

- 旧版可复用算法来自只读对象 93921ed。移除了原应用状态和 UI 层，新的 [Selection](../../crates/capture/src/selection.rs) 管理选区、调整、刷新和输出身份，[Editor](../../crates/annotation/src/editor.rs) 管理输入、草稿、工具作用域和固定目标。不同编辑器不共享文档或标注参数。
- 坐标均为物理虚拟桌面坐标，矩形右、下开区间。Frame 为物理步幅等于宽度乘 4 的非预乘 RGBA，冻结后共享只读像素。Image 用于 PNG、JPEG、OCR 及外部交换。Raster 为预乘 RGBA，仅用于内部合成。输出时先处理底图和指针的选区遮罩，再叠加文档，最后应用圆角、描边、方向和缩放。
- 取得 Output 后在后台检查 cancelled。写入和接收结果前仍需在宿主复查窗口、来源、剪贴板版本及 Selection::accepts。失败调用 complete(false) 保留几何，取消或销毁自动使旧任务失效。发布成功才更新外部历史和上次截图记录。
- 对输入图像限制 4000 万像素，每组冻结帧限制 64 个屏幕和 512 MiB 源像素。编辑历史合计最多 128 步或 96 MiB 估算值。每个渲染工作线程的字形缓存有字节与条目上限，窗口退出后在相同线程调用 clear_render_cache 释放，纹理缓存最多 8 张。线程调度、GPU 驻留和窗口生命周期由宿主另验。
- [会话测试](../../crates/capture/tests/session.rs)覆盖切换、撤销、刷新时序、输出重试与跨屏遮罩。[文档测试](../../crates/annotation/tests/document.rs)覆盖全部 16 种对象实际成像、擦除和序号、撤销重做、文字目标身份、限额及预览与导出的区别。

这里的多屏、DPI 和遮挡是内存合成条件。真实桌面冻结、UIA、键盘鼠标与输入法、窗口穿透、GPU 资源、文件对话框、系统剪贴板和贴图需要在原生套件单独验收。CPU 计时反映当前机器及构建负载，不足以单独判定实际交互帧率。

## 字形排版回归

对比两个源码树时，让每棵树使用自己独立的 Cargo 构建目录及输出目录。核对两个版本的 [text_layout](../../crates/annotation/examples/text_layout.rs) 内容一致，分别执行 `cargo build --locked --release -p lexift-annotation --example text_layout`，保存程序摘要。确保本机已安装 Arial、微软雅黑。交替运行基线与变更版本，避免在后台同时编译或跑其他计时。

在仓库根目录为每次运行分配唯一的 32 位小写十六进制编号。先以独占创建写入 `target/m10/text-<编号>.log`，前两行依次为 `id=<编号>` 和 `sha256=<大写程序摘要>`，随后追加用该编号作唯一参数的测量程序的完整输出。程序将 96、120 DPI 合成数据和 UTF-8 光标位置写入 `target/m10/text-<编号>/`。逐次核对运行前后程序摘要不变。

运行 `python -I -B scripts/capture-core/test_lettering.py` 核对负控。运行 `python -I -B scripts/capture-core/lettering.py --trial <编号> <大写程序摘要> --trial <另一编号> <另一大写程序摘要>` 复算。可用相同参数格式最多指定 16 个独立进程结果。对照程序检查计时样本数、合法字节边界、文字几何、每份 PNG 校验和及 FFmpeg 独立解码，并比较所有成品的完整 RGBA。字体、系统或渲染后端不同的结果不混为同一批。

### 高精度文字填充对照

仅在比较两种文字填充实现时使用 [text_blend.py](text_blend.py)。为变更前的程序 A 和变更后的程序 B 分别保留程序摘要。按 ABBA 或 ABBABAAB 的启动顺序追加 `--trial <编号> <大写程序摘要>` 参数给 `python -I -B scripts/capture-core/text_blend.py`，也可以依次传入两批共 12 轮。每次使用同一机器的相同字体及相同的文字样本。每个程序内部仍需每字节相同，两个程序的每个文字框、笔迹框、光标命中和不透明通道也必须相同。

此项专门度量填充算法带来的像素变化。若某张图没有变化、变化达到 1% 或任一通道变化超过 1 级，则不符合此批次。另行汇集各轮绘制的有序原始计时，复核中位数、最近秩 P95 和最大值。这个结果不能替代要求全部图像相等的原始排版对照，也不代表实际窗口帧率。
