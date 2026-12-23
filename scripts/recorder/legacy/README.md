# R-10 同机静音后端对照

比较 rc.18 的录制服务和当前 Lexift Next 录制服务。只测受控窗口、合成动态色卡和静止画面。旧版 Slint 应用、真实桌面采集、系统指针、录音设备、鼠标输入、录屏笔迹、预览及用户保存界面均不在本轮范围。不得用本轮结果替代宿主点击、音画同步或安装版验收。

## 复测

在新版工作树根目录，使用 Windows x64、MSVC Rust、PowerShell 7.4、Python 3.12+、NumPy 和支持可寻址 `fd:` 输入的 FFmpeg、ffprobe。只在独占且解锁的测试桌面运行 `--desktop`，两块显示器分别为 96 和 120 DPI。关闭其他测试、编译、负载采样后，先做 Smoke。生成目录都在 `target/m14/legacy/` 下。每次构建和会话使用各自的 32 位十六进制编号，不覆盖已有证据。

```powershell
python -I -B scripts/recorder/legacy/check.py
python -I -B scripts/recorder/legacy/prepare.py --build
```

将 `ready` 行打印的编号传给 `$build`。每次录制取 `legacy-run` 行最后一个编号作为 `$session`，先检查采集是否正常结束，再读取成片。

```powershell
python -I -B scripts/recorder/legacy/measure.py --desktop $build Smoke
python -I -B scripts/recorder/legacy/review.py $build $session
python -I -B scripts/recorder/legacy/measure.py --desktop $build Matrix
python -I -B scripts/recorder/legacy/review.py $build $session
```

Smoke 依次执行旧、新各 10 段。Matrix 按旧、新、新、旧执行四轮，每轮覆盖两种 DPI、30／60 帧、标准／高画质各 10 个动态片，另有两个不同 DPI 和帧率的静止片。共 320 个动态片与 8 个静止片。同一程序、同一对非激活色卡、同一 640 × 360 物理区域、同一静音策略。每次经过准备、开始确认、持续 2.2 秒、末帧标记、停止、封尾、保留成片、释放和回收。所有片段采集结束才做解码。Smoke 只作观察。

## 归档及隔离改动

- 版本来自 `v0.0.1-rc.18`，核对 [共存归档规则](../../coexist/archive.py) 的 `93921edddc2544df453bd962f0b83ef42eb09f45`。仅使用 `git ls-tree` 和 `git show` 读取原始对象。固定旧版 core 树、十个 Win32 源文件及许可证。临时工作区不加载旧版平台清单、应用、用户配置、桌面程序或工具包。两侧使用当前树的同一 Rust 编译器和 Release 配置，保留外部依赖版本与校验和。该条件与旧版交付包的原始编译器和链接选项可能不同。
- 旧脚本 `scripts/validate-screen-recording.ps1` 第 44–50 行调用忽略测试 `native_recording_matrix`。它可选用旧版输入控制夹具，旧版 `recording_capture.rs` 第 133、138 行直接调用显示器采集并启用系统光标。此处不运行这些入口。当前 [色卡](../Surface.cs) 不启用宿主模式，只通过原有私有消息改变色块。脚本核对已创建进程的两个窗口标识，原生程序再将 PID、线程、类、样式、可见性、非激活状态、客户区和整屏物理范围绑定到现有的 Next 录制权限。
- `screen_capture/capture.rs` 仅保留第 354–383 行的原生线程初始化守卫。旧版 `recording_capture.rs` 改为只允许这些窗口的 `CreateForWindow`，关闭并读回系统光标标志，采样前后复验权限。旧版仍保留自己的 D3D 设备创建、WGC 重建、帧到达、读回和末帧逻辑。新增权限复验会给旧侧带来少量开销。Next 走其 `native-tests` 后端和真实子进程协议。两个实现均未采集显示器内容。
- `screen_recording/mod.rs` 禁用预览、保存和真实设备模块。旧版 `audio::Sources` 的静音路径不变，设备构造固定拒绝。旧第 205 行改为只使用本轮私有工作目录。第 565 行在原始封尾诊断点提取已有计时器、帧数和内部阶段统计。旧版时钟、色彩转换、Media Foundation 软件编码器及码率算法保留原文。两边均于封尾确认后复制完整成片，复制不计入停止耗时。
- 每个构建的 `legacy.diff`、`source.json` 和 `build.json` 可逐项核对变更、源码指纹、程序摘要和工具链。构建先离线裁剪锁文件并核对所有保留的注册表依赖，再以 `--locked --offline --release -j 1` 编译。若源码已变，更换构建和会话。复查已采集结果会记录当次分析脚本摘要。

## 判据及边界

- 首编码沿用两侧服务内部从处理 Start 到首次观察到编码计数的上界，停止按处理 Finish 至封尾可用计算。旧侧包含重新建立采集和原始文件改名，当前侧包含独立生产进程回收。各自的 finalize 和 delivery 内部边界有差异，作为诊断指标保留。准备、启动通知和停止通知分别在公共控制器测量。准备加首编码只表示这两段之和，不代表用户点击至成片的整体计时。
- 原生收据按每片重算分组。复用 [同机比较阈值](../compare.py) 的最近秩 P95，总体与 8 组均需满足首编码 ≤ 750 ms、停止 ≤ 2 s、相对旧版本增加 ≤ 10%。任一组不足 20 个样本均标为观察。旧版自身的绝对门槛另列。
- 所有成片独立检查 SHA256、唯一无声 H.264 High 视频流、时间基、每帧 PTS、尺寸、帧率、时长、色域、原色及编号。动态画面沿用 [逐帧校验](../verify.py) 的标记变化率和内部更新率下限 27／54 Hz。静止画面必须保留固定编号，直到最后一段受控终止标记。按帧计算 18 个标记块和 4 个固定色块中心的通道平均绝对误差。该指标只反映色块中心，不能代表全图细节或真实视频内容。
- `runs/<会话>/` 中的 `plan.json`、各轮 `native-*.jsonl`、`captured.json`、成片和 `decoded-*.jsonl` 保留逐段证据。采集失败写入阶段与轮次，解码失败继续核对其余片段且整轮不出通过结论。每次审阅独立生成 `review-*.json`。不提交生成目录、窗口标识、合成成片或任何个人路径。
