# 录制预览与视频编辑

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 真实预览

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| V-01 | 录制完成自动打开独立预览，首帧暂停且不出声 | 保留真实解码首帧交接，按新规则进入任务栏及 Alt+Tab | 首帧实际呈现前仍有录制控制条。准备失败或重试时原成品可直接另存。以交换链读回和桌面像素核实首帧。外部前台不被抢回，任务切换定位同一内容，关闭后 Shell 条目消失 | `domain/recording_preview.rs` `windows/screen_recording/preview/surface.rs` `releases/recording-preview.md` 计划 | [原生通过](../media-results.md)、[自动化通过](../media-results.md)、[实际失败](../media-results.md)、待验 |
| V-02 | 采集屏工作区内等比展示，标题拖动、边缘缩放，控制条、时间区与视频分离 | 重做为独立正式操作路径 | 以 640×360 和 960×760 起测，切双屏、中英和主题。覆盖准备、暂停、播放、失败、两类导出进度、裁剪、变速和声音选项。检查小窗可见画面、当前时间、原时长、保留范围与预计成品时长，控制区互不遮挡 | `ui/recording-preview.slint` `releases/recording-preview-ui.md` | [原生通过](../media-results.md)、待验 |
| V-03 | 播放、暂停、试听静音、结尾停帧和从头重播 | 保留真实媒体时钟，不轮询维持静止画面 | 无声片禁用声音选项，播放到末帧不循环，再按播放回保留起点。暂停时只在定位、尺寸改变或必要重绘呈现。切换静音不改导出音轨。解码失败保持保存和退出入口 | `windows/screen_recording/preview/engine.rs` `windows/screen_recording/preview/worker.rs` `domain/recording_preview.rs` | [原生通过](../media-results.md)、待验 |
| V-04 | 独立拖动播放头定位，播放中拖动先暂停，定位后按原状态恢复 | 保留请求号及已呈现位置 | 非关键帧、同帧、快速连续拖动、按下松手同一事件轮次、拖动 Esc 撤回、定位期间静音。检查最后目标的实际编号和对应解码 PTS，未呈现结果不能解除忙碌，旧回调不能恢复旧播放状态 | `ui/recording-trim.slint` `domain/recording_preview.rs` `releases/recording-preview-validation.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、待验 |
| V-05 | 关闭确认、保存取消和失败恢复 | 保留先停播再决策 | Esc 分层收起下拉、取消拖动、退出裁剪或请求关闭。未保存时确认丢弃，取消不丢源和位置，保持暂停。关闭准备中、重试中、保存中及切换前台分别测。保存成功或明确丢弃才恢复截图前状态 | `domain/recording_preview.rs` `annotation/recording_preview.rs` | [原生通过](../media-results.md)、[自动化通过](../media-results.md)、待验 |
| V-06 | 音画同步、独立实际呈现与设备时钟校准 | 保留单独的回放基线 | 两种帧率、两种 DPI、无声和带音轨，20 轮短测另加十分钟闪光脉冲。独立解码确认源事件与实测呈现编号。报告原始回环与前后独立校准的不确定区间，软件同步误差上界 ≤50 ms、首尾漂移 ≤20 ms。物理声学和屏幕发光另验 | `preview/audio_test.rs` `releases/recording-preview-validation.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、[环境未覆盖](../media-results.md)、待验 |

## 片段、画面与声音

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| V-07 | 保留区间两把手、键盘逐帧、恢复全部 | 保留原始帧索引左闭右开，最短一帧 | 各自命中播放头和左右把手，拖动中只改草稿，松手或左右键确认。首帧、末帧、单帧、非关键帧、末端、反向拖动和长片。播放和定位不越区间，结束停在最后保留帧。恢复完整范围后暂停在首帧 | `domain/recording_trim.rs` `ui/recording-trim.slint` `releases/recording-trim.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、待验 |
| V-08 | 暂停帧上拖动、移动和调整画面裁剪，恢复完整画面 | 保留 NV12 对齐与实际画面确认 | 原始视频坐标四边 2 px 吸附，至少 16×16。应用、恢复、取消、丢捕获、缩放和异 DPI。保留播放位置、时间区间与静音。确认后只显示保留范围。对照原帧 Y 和 UV 及两侧边缘，MP4 和 GIF 都不能错行或混入裁外内容 | `annotation/recording_frame_crop.rs` `windows/screen_recording/trim.rs` `releases/recording-frame-crop.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、待验 |
| V-09 | 1×、1.5×、2× 同时影响播放和成品，默认 1× | 保留原时间轴与成品时长分离 | 切换后保持暂停，速度操作需匹配确认结果。30／60 档各测首尾和画面裁剪叠加。成品帧数按源帧数除倍速向上取整，多帧保留末帧，单帧仍可输出。实际音频时长和双声道基频与原片对照，保留音高 | `domain/recording_trim.rs` `windows/screen_recording/trim/tempo.rs` `releases/recording-speed.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、待验 |
| V-10 | 成品声音为原声、50% 音量或移除音轨。试听静音独立 | 保留混合音轨统一调整，禁用不可用状态 | 受控 440／660 Hz 双声道，解码及回环比较，半音量各声道 RMS 约为原值一半，移除后 MP4 只含视频流。切换时保持试听静音，单独静音不影响输出。无音轨输入、快速切换和失败取消不产生错误选中态 | `domain/recording_preview.rs` `windows/screen_recording/encoder.rs` `releases/recording-export-audio.md` | [原生通过](../media-results.md)、[环境未覆盖](../media-results.md)、待验 |
| V-11 | 完整状态另存 MP4 与编辑后 MP4 有不同发布路径 | 保留全保真直存和必要重编码 | 完整时段、全画面、1×、原声同时成立时对照源与目标 SHA256。任一编辑需独立解码验证帧序、首尾、像素范围、帧率、画质、时长及 AAC。10 分钟组合片两种裁剪、2×、半音量重测同步和漂移 | `windows/screen_recording/trim.rs` `windows/screen_recording/save.rs` `releases/recording-export-audio.md` | [原生通过](../media-results.md)、待验 |

## GIF 与安全发布

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| V-12 | 保存对话框中的 GIF，MP4 为每次默认 | 保留固定分享参数，不自动截短 | 按裁剪及变速后时长检查 60 秒边界，超限提示用户改范围或 MP4。15 fps、最长边 960 px、等比、小图不放大、静音、无限循环。独立解析帧延迟，最少 20 ms，检查总时长和多帧首尾。单帧、奇数宽和不足整帧尾段逐一测 | `domain/recording_gif.rs` `windows/screen_recording/gif/mod.rs` `releases/recording-gif-export.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、待验 |
| V-13 | 两遍流式 GIF 编码，全局调色板、固定空间抖动 | 保留质量和内存边界 | 颜色分析最多 60 张代表帧，不保留整段像素。64 MiB 工作缓冲与解码器分开报告。正负行距、裁剪右边缘、强对比色条、渐变、静态与高速运动源逐帧比对。分析、编码、封尾前各取消，源与旧目标不变 | `domain/recording_gif/palette.rs` `windows/screen_recording/gif/reader.rs` `releases/recording-gif-export.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、待验 |
| V-14 | 原生保存对话框、重名确认、同目录原子发布 | 保留选择路径后才处理，隔离 Shell 生存期 | 切换格式同步正确扩展名，大小写、中文长文件名、错误后缀、同名拒绝和显式替换。模拟助手退出、共享冲突、写入及封尾错误、导出取消。保留原片、编辑参数和暂停位置供重试，禁止遗留临时文件、隐藏窗口与辅助进程 | `windows/screen_recording/save/host.rs` `windows/screen_recording/save.rs` `releases/recording-preview-validation.md` | [原生通过](../media-results.md)、[自动化通过](../media-results.md)、[实际失败](../media-results.md)、待验 |
| V-15 | 关闭后播放器、绘制表面、文件、声音会话与导出任务退役 | 保留可测资源所有权 | 交替播放、定位、撤销导出、重试、关窗及打开新片 100 轮。检查真实窗口、线程、解码器、GPU、临时路径锁、文件可删除性和延迟回调。退出收尾顺序早于原成品释放，不改图片历史和 R | `preview/resource_test.rs` `windows/screen_recording/preview/worker.rs` `releases/recording-preview-validation.md` | [原生通过](../media-results.md)、[自动化通过](../media-results.md)、待验 |

## 旧版合成样本独立复核

2026-12-14 使用本机 FFmpeg 与 ffprobe 9.0.1 仅读取旧版忽略目录内画面裁剪专项的六个受控文件。全部可完整解码，逐帧 PTS 从零开始且单调增长，四个裁剪结果每帧左四分之一为绿、右四分之一为蓝。没有启动旧应用或读取用户录像。

| 样本 | 解码尺寸与帧数 | 视频时长 | 音轨 |
|---|---|---|---|
| source.mp4 | 160×120，60 帧 | 2 s | AAC-LC 48 kHz |
| cropped.mp4 | 80×64，36 帧 | 1.2 s | AAC-LC 48 kHz，轨长 1.216 s |
| cropped.gif | 80×64，18 帧 | 1.2 s | 无 |
| source-60.mp4 | 160×120，120 帧 | 2 s | 无 |
| one-60.mp4 | 80×64，1 帧 | 约 0.0167 s | 无 |
| one-60.gif | 80×64，1 帧 | 0.02 s | 无 |

首次将单帧 GIF 转 rawvideo 时 FFmpeg 默认输出两帧，和 ffprobe 单个时间戳的断言冲突。复核时采用逐帧直通参数 `-fps_mode passthrough`，返回一帧。多帧 GIF 的汇总帧率字段为 50/3，实际延迟依次为 7、6、7 厘秒循环，应按 18 帧／1.2 秒计算。另见旧版两份 GIF 第 79 列中央像素约为 RGB(97, 0, 103)，同位置 MP4 约为 RGB(0, 0, 253)。该色差的成因未定位，需比较色度处理、裁剪与量化的先后顺序，不能因中央色块匹配而忽略边缘。

旧预览专项的十分钟软件校准后最大偏差上界 26.6796 ms、漂移上界 15.8953 ms，原始回环最大差 138.6874 ms。两种口径都保留。旧版处理对象为当前录制成品，没有多轨、外部视频导入或中间删段的已交付证据。
