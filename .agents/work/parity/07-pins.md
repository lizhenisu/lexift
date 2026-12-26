# 图片、文字与实时窗口贴图

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 普通图片贴图

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| N-01 | 截图按钮、Ctrl+T、中键、剪贴板图片、长图、编辑器及图片历史均可贴图 | 合并创建与首帧交接，保留各自来源 | 普通、异形、透明孔洞、大图分别测试。打开不抢焦点，不在 Shell 列表。小图原物理尺寸，过大适配工作区。截图短边不足 24 px 需提醒，Enter 继续、取消退出，不再询问只在成功保存偏好后生效 | `domain/pinned_image.rs` `features/pin-interaction.md` `releases/screenshot-masked-pin.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-02 | 多张图片独立拖动、缩放、关闭，右键或 Shift+F10 菜单 | 保留单实例策略和键盘路径 | 混合相同图片及不同图片，拖到异 DPI 屏，按下后移出、丢捕获、松手无粘滞。子菜单方向键进入、左键返回、Enter 执行、Esc 逐层关闭，菜单销毁后立即截图无残影。关闭本张不影响其他图 | `pinned_screenshot/menu.rs` `releases/multi-pin-interaction-2026-10-13.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-03 | 置顶、窗口阴影默认开启，独立可关闭 | 保留状态与窗口边界分离 | 在多张图之间切换，窗口重排不恢复已关置顶。内容边缘与阴影在两种 DPI 连续，外边距不参与缩放、命中和原图输出，失败回滚。开关不夺前台 | `pinned_screenshot/policy.rs` `windows/pinned_image.rs` `releases/pinned-image-menu-2026-10-14.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-04 | 右键预设倍率 25／50／75／100／150／200% 和适应工作区 | 保留物理倍率和精细滚轮 | 100% 时一原图像素对应一物理像素。预设以内容中心为锚，滚轮每档约 1.1 倍围绕指针，高分辨率滚轮累积。越界仍留可操作区域，适应不放大小图。超预算提示不可用，不能悄悄降低倍率 | `pinned_screenshot/zoom.rs` `releases/pin-image-zoom.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-05 | 位置大小锁定，允许其他非几何操作 | 保留受锁的撤销边界 | 锁定后拒绝拖动、缩放、裁剪、旋转与翻转，包括正方形。遇涉及尺寸或方向历史停在该项。仍可标注、识别、调色、隐藏标注、置顶、复制、保存及关闭。工作区变化可作必要调整，解锁后原操作恢复 | `domain/pinned_image/interaction.rs` `domain/pinned_image/transform.rs` `releases/pin-lock-passthrough.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-06 | 右键开启鼠标穿透，托盘统一恢复，管理窗口单张恢复 | 保留输入和显示策略独立 | 底层实际收到单击、右击、拖动、滚轮，贴图不消费本地键盘。检查短提示不抢焦点。恢复一张失败只保留该张穿透，可重试，其他锁定、透明度和阴影不变。截图期间不得显示用户已隐藏项 | `pinned_screenshot/policy.rs` `windows/pinned_image.rs` `releases/pin-lock-passthrough.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-07 | 透明度 100／80／60／40／20% 每窗单选 | 保留仅显示衰减 | 按受控双色底图实测合成，各像素只衰减一次，控制点和工具条不变。锁定可调，穿透先恢复，编辑中先收尾。复制／保存／OCR 和历史底图保持原 Alpha，再截图读到实际合成。新建图默认 100% | `domain/pinned_image/interaction.rs` `releases/pin-opacity.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-08 | 标注、结束编辑、隐藏标注，保存和复制可在编辑中进行 | 复用共享文档，保留原窗口与工具状态 | 切入暂停桌面标注，同一时刻只编辑一张，其他可用。编辑期间查看／绘制切换，Space 切回上次工具，完成或 Esc 后恢复桌面鼠标模式。隐藏标注按已确认裁剪范围输出底图，恢复后对象与历史完整，复制保存不结束编辑。两档 DPI 实际拼音组字、提交、重开和取消，核对再次导出 | `annotation/pin_editor.rs` `releases/pinned-image-annotation-2026-10-14.md` | [实际失败](../scrolling-picture-results.md)、[原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-09 | 编辑视口局部放大、平移、可撤销裁剪 | 保留编辑视图与普通显示返回位置分离 | 长图超工作区进入，浏览时按空格切换、拖动 Esc 复原，失焦保留。放大至坐标精度边界拒绝无效比例。裁剪暂看完整底图，取消还原原视口，确认固定原左上角，可再扩回。退出编辑保留普通倍率，缓冲不按放大倍数无界增长 | `annotation/pin_crop.rs` `pinned_screenshot/zoom/raster.rs` `releases/pin-image-crop.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-10 | 普通及编辑贴图右键旋转、翻转、灰度、反色、亮度、对比度 | 保留非破坏操作与完整历史 | 四方向操作固定内容中心，奇偶尺寸反复旋转无漂移。亮度和对比度各九档，0 只取消对应项。失败保留旧图，换图后过期合成无效。与独立编辑器对照输出和 OCR 方向、遮罩、透明度和颜色运算顺序 | `pinned_screenshot/transform.rs` `releases/pin-image-transform.md` `releases/pin-image-color.md` `releases/pin-brightness.md` `releases/pin-contrast.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-11 | 识别与查看文字、复制图像、保存图片、关闭 | 保留完整分辨率和单个输出任务 | 局部放大至边缘，检查输出仍覆盖整张已确认区域，不含菜单、光晕及控制点。OCR 只读确认底图。含标注图片导出需与确认状态一致。保存取消、写失败保留贴图，关闭时取消未完成输出并销毁回调 | `domain/pinned_image.rs` `releases/pin-image-ocr.md` `features/image-save-formats.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、[原生通过](../m9-results.md)、待验 |

## 文字与实时窗口

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| N-12 | 托盘把剪贴板文字贴成只读窗口，每张最大 64 KiB，最多 20 张 | 保留一次性读取与显式拒绝 | UTF-8 字节边界、多字节、换行、全空白、无文本、超限和第 21 张。创建不改剪贴板，默认置顶、被动显示，标题拖动、边缘调整、滚动可读，不淘汰已有内容 | `domain/text_pin.rs` `controller_text_pin.rs` `releases/text-pin.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-13 | 文字贴图可选片段、全选、复制全文和切置顶 | 保留原始文本及历史排除标记 | 实际鼠标选择和 Ctrl+A／C，对照 CRLF、表情、首尾空格、长链接。受控占用后可重试同一片段。检查历史排除，Esc 先关菜单后关图，关闭后不进入最后关闭图片或图片历史 | `bridge/text_pin.rs` `ui/text-pin.slint` `releases/text-pin.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-14 | Windows 实时窗口贴图，截图内 Alt+W 或更多菜单 | 保留整窗与客户区局部两条路径 | 矩形和多窗口未确认时取悬停顶层整窗，确认后取当前范围，异形取外接框。未确认手绘或多边形时退出截图。客户区边缘恰好命中与越界 1 px、其他窗口遮挡、源切换及已有标注确认取消分别测。首帧失败可重新框选 | `domain/pinned_image/live.rs` `windows/screen_capture/window_pin.rs` `features/screenshot-mode.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-15 | 同一时刻仅一张实时图，可与普通贴图共存 | 保留源身份、拖动、缩放、置顶、统一显隐与有界采集 | 编号帧窗口和独立视频程序，移动、最小化及还原、同尺寸换源、源缩小越界和 DPI 变化。暂停保留最后画面，条件恢复继续。遮挡时仍更新，画面无光标。验证双缓冲、读回和交接 128 MiB 预算及数据丢弃策略 | `lexift-app/src/window_pin.rs` `windows/screen_capture/window_pin.rs` `releases/window-pin-gate.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-16 | 主动冻结为普通图，或源窗口关闭后自动冻结 | 保留最后已显示原分辨率帧，禁止取尚未呈现的新帧 | 比对最后显示编号和冻结后解码像素。同一 HWND 保留几何、置顶与显隐，后续标注、OCR、复制和保存正常。直接关闭实时图不影响源且不进入最后关闭记录。创建或冻结本身不更新历史或 R | `domain/pinned_image/live.rs` `releases/window-pin.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |

## 托盘、管理与恢复

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| N-17 | 统一隐藏和恢复，用户隐藏与截图临时隐藏分开 | 保留目标快照、原状态和部分成功 | 混合三类贴图，隐藏后新建一张不受旧批次影响。恢复不激活。失败项独立保留并可重试。编辑、拖动、截图、OCR 或输出期间拒绝冲突，不登记延后动作。用户已隐藏项不因截图返回、恢复穿透而显示 | `domain/pinned_image/visibility.rs` `releases/pin-visibility.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-18 | 管理贴图按创建顺序显示缩略图或摘要，可逐张显隐、定位、恢复输入或关闭 | 保留不同类型复合身份与键盘访问 | 键盘选择，图片和文字同编号不串项。定位边框按目标所在屏绘制，捕获排除、不抢焦点并到期销毁。实时关闭需确认，Esc 后回列表，冻结后保留选中位置。开始截图时管理窗口与边框都退役 | `domain/pinned_image/manager.rs` `bridge/pin_manager.rs` `releases/pin-manager.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| N-19 | 托盘恢复上一次关闭的普通图片 | 保留进程内单条快照，成功消费 | 旧 HWND 已毁，新实例无激活。检查可重新编辑对象及扩大裁剪，撤销从恢复状态起步。保留位置、倍率、锁、阴影、置顶和透明度，穿透关闭。原屏缺失按入口工作区重放，失败可重试。新一次关闭替换旧记录，退出后清空 | `domain/pinned_image.rs` `releases/restore-closed-pin.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、[自动化通过](../style-save-results.md)、待验 |
| N-20 | 多贴图退出与闭合回调 | 保留逐实例资源所有权 | 开启普通、穿透、编辑、文字、实时和用户隐藏窗口，分别挂起复制、预览和识别，再依次关闭及整进程退出。验证输入桥、定时器、视图、采集线程和纹理全部退役，无法以已隐藏代替已关闭 | `releases/pin-exit-stability.md` `windows/pinned_image.rs` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |

## 证据边界

旧版窗口贴图专项先出现低于 27 fps 的数据，后续在无其他编译与回归干扰下两屏各 10 轮，每轮分别测 4.5 秒无遮挡和完全遮挡，最终均超过 27 fps。100% 屏用 1900×1020，125% 屏用 1920×1080，遮挡更新中位数分别 29.97、29.86 fps。100% 满屏 1920×1080 在该轮未过实际入口，不能外推。新版本须重新比对桌面变化、首帧与退役时延、同源像素，分类排查额外句柄，不把历史第三方归因直接套在新进程上。
