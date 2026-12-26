# 屏幕录制与实时声音

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 准备与控制

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| R-01 | 静态截图确认后按 G 或录屏按钮，范围限定单屏 | 保留物理坐标与原选区独立 | 矩形及异形外接框，跨屏和间隙拒绝。奇数边向外补一像素不越所属屏幕，右下角回补左上边。显示实际编码范围，取消后原截图尺寸、标注及贴图行为不变。预检 3 个 BGRA 和 2 个 NV12 缓冲不超过 64 MiB | `domain/screen_recording.rs` `annotation/screenshot_recording.rs` `releases/screen-recording-mp4.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、[实际失败](../media-results.md)、待验 |
| R-02 | 开始按钮立即录制，旁侧可选 3、5、10 秒倒计时 | 保留单次选项、非激活提示与取消 | 提示真正显示后起算，录制前不得采集。倒计时隐藏操作条，保留范围与已确认标注，外部 Esc 由原应用处理。取消恢复区域、配置和工具条位置。到期先退役提示再捕获，双击、迟到回调与恰好取消不重复启动 | `annotation/recording_countdown.rs` `releases/recording-countdown.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、待验 |
| R-03 | 视频选择 30／60 fps、标准／高清，每次默认 30 高清 | 保留按源像素和帧率换算码率，拒绝静默降档 | 1080p30 目标 8／12 Mbps，1080p60 为 16／24 Mbps。准备只协商，不创建成品。开始及暂停时锁定选项，换音源失败不改已生效值。实测码率、编码协商和实际内容更新率分别报告 | `domain/screen_recording.rs` `windows/screen_recording/encoder.rs` `releases/recording-video-options.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、待验 |
| R-04 | 录屏控制条与标注工具条独立可移动，工具条保留范围反馈 | 保留鼠标操作与绘图切换 | 下层受控窗口真实计数点击、拖动、滚轮。绘图限制录制范围，移控制条进区、展开菜单、显示被动反馈，逐帧验视频无范围框、按钮、控制点和提示。录制含系统指针，原桌面标注及可见贴图只读，用户隐藏贴图不出现 | `annotation/recording_chrome.rs` `windows/recording_capture.rs` `windows/recording_window.rs` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、[环境未覆盖](../media-results.md)、[实际失败](../media-results.md)、待验 |
| R-05 | Ctrl+Alt+F9 暂停／继续，Ctrl+Alt+F10 完成，均可改键 | 保留临时注册和逐项失败处理 | 准备及倒计时未占键，真正开始前登记，暂停保持，结束、取消、中断、退出及失败全注销。分别独占单键和双键，仍可录制，提示以实际成功值为准。重复输入、旧代注册返回、未退役监听和快速新会话不串键 | `domain/recording_hotkeys.rs` `windows/hotkey/recording.rs` `releases/recording-hotkeys.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、待验 |
| R-06 | 全局键与编辑、菜单和模态操作冲突 | 保留输入优先级和局部关闭规则 | 原应用在前可控制录制，菜单、快捷键录制、拖动、绘制期间拒绝抢键。文字和参数输入时暂停忽略，完成提交后进入末帧流程。控制条有焦点 Esc 或 Alt+F4 取消，外部应用的 Esc 不被吞。切换中按键不补执行 | `features/recording-hotkeys.md` `annotation/screenshot_recording.rs` `scripts/validate-screen-recording-focus.ps1` | [原生通过](../media-results.md)、待验 |
| R-07 | 暂停／继续可反复操作，取消返回原冻结截图 | 保留活动时钟与工作文档回滚 | 动态、静止、暂停时修改标注、再继续，解码编号检查暂停片段未写入、恢复首帧不是暂停前旧帧。暂停中结束时长截止暂停边界。取消丢弃录制新对象，恢复旧截图及工具条，临时文件释放，R 和图片历史不变 | `domain/recording_clock.rs` `domain/screenshot_recording.rs` `releases/screen-recording-mp4.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、待验 |
| R-08 | 完成先交付标注末帧，再封尾并进入预览 | 保留请求直到真实可保存成品就绪 | 结束前输入中英文文字、调参数、创建马赛克及放大镜，包含暂停时结束。独立解码真正最后一帧核对编号和对象像素，不用固定毫秒偏移猜末帧。未成功封尾不得报成功，预览失败保留已封尾资源可重试 | `annotation/recording_scene.rs` `windows/screen_recording/mod.rs` `releases/recording-video-options.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、[环境未覆盖](../media-results.md)、待验 |

## 媒体合规与故障

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| R-09 | 软件 H.264 High、NV12、BT.709 有限范围 MP4 | 保留已验证软件路径，硬件须单测 | Windows Release 两屏各四种视频组合各 10 轮共 80 成品，交替静音与系统声。ffprobe 核对真实流、分辨率、时基及每帧色彩元数据，FFmpeg 全解码。核对帧数、单调 PTS、无间隙，活动时长差不超过一帧加容器时基 | `windows/recording_pixels.rs` `windows/screen_recording/encoder.rs` `scripts/validate-screen-recording.py` | [原生通过](../media-results.md)、[自动化通过](../media-results.md)、待验 |
| R-10 | 实际动态帧率、静止容错和启停耗时 | 保留严格的动态更新率，补旧脚本缺口 | 源以高于目标频率刷新可校验编号。逐帧读出标记，动态片最少 27／54 次变化每秒对应 30／60 档。静态片不误判为丢失。输入至首编码确认 P95 ≤750 ms，停止至封尾可用 P95 ≤2 s，同机代表路径退化不超过 10%。分别记录采集、转换、写入、解码耗时 | `scripts/validate-screen-recording.ps1` `scripts/validate-screen-recording-final.ps1` `releases/recording-video-options.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、[实际失败](../media-results.md)、待验 |
| R-11 | 画面质量与检查器可信度 | 保留独立读回和负夹具 | 色块、编号、细线、指针、变化背景和区域边缘逐帧对照，标记与提交记录匹配。向验证器提供截断、失踪、帧数错误、颜色错误、重复编号及低更新率文件，应各自失败并保留原始结果 | `scripts/validate-screen-recording-verifier.py` `scripts/validate-screen-recording.py` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、[环境未覆盖](../media-results.md)、待验 |
| R-12 | 过载、来源失效、显示变化与异常封尾 | 保留可恢复中断成品，独立区分失败和取消 | 注入 20／50／100 ms 编码积压，设备失效、源关闭、布局改变和捕获错误分开复测。有有效片段则标中断并完整解码，布局已失效不复活旧截图。无有效数据时无伪成品，后续立即同进程重试成功。两屏截留实际设备回执，测等待中取消、超时与退出。图形错误不得误锁音源，重试后旧提示消失，之前的进程、读线程和半成品均应退役 | `windows/recording_gate/fault.rs` `scripts/validate-screen-recording-layout.py` `releases/screen-recording-gate.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、[实际失败](../media-results.md)、[环境未覆盖](../media-results.md)、待验 |
| R-13 | 创建、写入、封尾、路径重名和取消失败 | 保留同目录临时文件与原子发布 | 受控文件锁、写入配额和封尾故障，保留既有目标，无未封尾文件冒充成功。逐类故障后继续同线程正常录制。20 轮取消加 100 轮生命周期，核实句柄、线程、控制窗、编码器、GPU 和临时会话退役，单列驱动或第三方常驻对象 | `windows/recording_gate/resources.rs` `scripts/summarize-screen-recording.py` `releases/screen-recording-gate.md` | [原生通过](../media-results.md)、[自动化通过](../media-results.md)、待验 |

## 音频与音画同步

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| R-14 | 无声、系统、麦克风、双声源四种，首开默认无声 | 保留明确选择和设备边界 | 新请求不记上次音频。只在受控、获准环境录真实输入。无声必须无音轨，其余为单条 AAC-LC、48 kHz、双声道。独立声源频率经解码可区分，双源各 50% 混合不削顶。检查开始及暂停不能切换，无自动替换设备 | `domain/recording_audio.rs` `windows/screen_recording/audio_capture.rs` `releases/screen-recording-audio.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、[环境未覆盖](../media-results.md)、待验 |
| R-15 | 设备格式转换、时间戳校正、排空与补齐 | 保留有界音频队列与空闲回环语义 | 单声道、立体声、环绕、设备漂移、乱序、无效时间戳、静默到恢复、脉冲内缺口。500 ms 积压与 8 MiB 预算分别测，回环重排窗 100 ms。麦克风启动或恢复必须有有效 PCM，旧 PCM 清理后再重试。末尾排空后校验 AAC 填充与尾音 | `windows/screen_recording/audio.rs` `windows/screen_recording/audio_convert.rs` `domain/recording_audio.rs` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、[环境未覆盖](../media-results.md)、待验 |
| R-16 | 声音中断应可感知，不能暗降为无声 | 保留已接纳片段与设备级错误分类 | 分别测试无设备、初始化失败、权限拒绝、默认设备改变、录制中断开、音频服务停止和积压。故障注入与物理设备单列。操作必须限于隔离环境，不能更改日常设备或服务。重试不能带上旧采样 | `windows/screen_recording/audio_source.rs` `releases/recording-audio-validation.md` | [自动化通过](../media-results.md)、[原生通过](../media-results.md)、[环境未覆盖](../media-results.md)、待验 |
| R-17 | 长录制及多次暂停后声画仍应一致 | 保留实测同步和测量不确定度 | 1080p60 高清双源，6 段共 10 分钟活动录制，5 次暂停恢复。约 300 个独立闪光与音频脉冲，按真实事件配对，逐段核对边沿、缺包、重复及同步误差。系统声参考上界 ≤50 ms、首尾漂移 ≤20 ms，原始值与校准区间并报。麦克风物理声学需独立声源和时钟 | `windows/screen_recording/audio_visual_fixture.rs` `releases/recording-audio-validation.md` `releases/recording-video-options.md` | [原生通过](../media-results.md)、[环境未覆盖](../media-results.md)、待验 |

## 证据边界

旧版 60 fps 曾仅有约 49 次内容更新每秒，双声源长测亦曾在 492.55 秒中断。后续视频选项专项 80 个成品实际更新最低 30／60 fps，十分钟约 59.998 fps，300 个系统声事件误差上界 27.148 ms，首尾漂移上界 2.878 ms。旧门槛脚本只对动态 30 fps 强制检查 27 fps，且其最初版本针对单视频流，不能直接据此认定 60 fps 或有音轨文件达标。旧版的真实麦克风声学、权限拒绝、物理拔除、服务停止、HDR 等不能继承为已通过。历史 AMD 色彩和 NVIDIA 退役资格均曾失败，不能将硬件探测当作已交付能力。
