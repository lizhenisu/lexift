# 命令、剪贴板、图片与截图历史

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 不同数据的保留边界

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| H-01 | 新版最近使用的命令 | 新增独立 SQLite，仅记录成功命令 ID 和时间 | 执行成功、失败、取消、双击、关闭后迟到、数据库锁定、崩溃重启和清空。只验收实际成功项，核对顺序和持久性，检查表、索引、WAL、临时文件与日志无测试正文、图像、凭证、路径或搜索词。出错不重复执行命令 | 计划 | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[实际失败](../style-save-results.md)、待验 |
| H-02 | 划词工具条第三个按钮打开文字历史，主动启用前不监听 | 保留默认关闭和明确同意，独立于近期命令 | 首次打开与空目录、配置写失败、重启、暂停记录分别测试。确认保存后才注册事件并读取当前文本一次，暂停保留现有记录并撤销监听。历史窗口独立，退出不恢复旧工具条 | `domain/clipboard_history.rs` `windows/clipboard_history/monitor.rs` `features/clipboard-history.md` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[环境未覆盖](../style-save-results.md)、待验 |
| H-03 | 文本按完整内容精确去重，默认 50 条，可设 10 至 200 条 | 保留单条 1 MiB UTF-8、总计 16 MiB 的限制 | 首尾空白、多行、换行差异、表情、多字节边界、超限、精确重复。重复移顶保持 ID，超限从最旧处淘汰。快速降低数量、停用、删除与异步写入交错时不能复活旧记录 | `domain/clipboard_history.rs` `domain/settings.rs` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md) |
| H-04 | 排除凭证、敏感复制、模拟取词临时内容及 Windows 排除标记 | 保留剪贴板序列归属和隐私保护 | 测试受控敏感文本、文字贴图复制、格式排除标记、模拟复制快照、用户并发复制与取消临时取词。只排除应用持有的临时序列，保留真实用户新内容，图像不写进文字历史 | `windows/clipboard_history/monitor.rs` `windows/clipboard_history/transient.rs` `windows/clipboard.rs` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[环境未覆盖](../style-save-results.md)、待验 |
| H-05 | 用户级 DPAPI 加密，后台串行原子写入 | 保留版本化密文文件或等效加密隔离，不混入普通命令表 | 合成哨兵验证文件无明文，同一用户重启可读。截断、额外字节、无法解密、只读、并发慢写、进程退出时最后一次写入。损坏原文件须保留到用户明确清除，禁用明文降级，旧版存储不变 | `windows/clipboard_history/store.rs` `lexift-app/src/clipboard_history.rs` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md) |
| H-06 | 无激活历史窗，可固定、拖动、八向调整及打开设置 | 保留固定和临时两种状态 | 标题区域拖动、边角、窄窗、整页提示、长文省略和列表滚动。未固定时外点、新划词、粘贴成功关闭。固定后切应用、新选区、设置及粘贴保留原窗口，重复请求复用，Esc 关闭销毁且无旧定时器 | `bridge/clipboard_history.rs` `ui/clipboard-history.slint` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md) |
| H-07 | 点击条目直接粘贴，实际目标按每次操作重新确认 | 保留双重 UIA 校验，补剪贴板版本检查 | 受控输入框、切焦点、密码／只读、UIA 缺失、修饰键按住或窗口已关。写前复核前台、焦点、运行时标识、取消和剪贴板版本。合法目标一次写完整文本、一次 Ctrl+V，不抢焦点、不自动再试。不能确认则零写入零注入，反馈阻止穿透点击 | `windows/clipboard_history/paste.rs` `features/clipboard-history.md` 计划 | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[环境未覆盖](../style-save-results.md)、待验 |
| H-08 | 单行独立复制、等待和约 1.5 秒对号，删除二次确认 | 保留身份保护，避免重排误操作 | 复制不粘贴不关窗，等待时冲突动作受控。鼠标按下后列表重排、删除后异步完成、连续点击及换行确认。首次删除不清，二次只删目标，关闭、换页和过期计时不改新行。错误后重试完整正文 | `domain/copy_feedback.rs` `features/copy-feedback.md` `domain/clipboard_history.rs` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md) |
| H-09 | 设置内清空剪贴板历史 | 保留确认，新版命令记录和图片历史分别处理 | 默认聚焦取消，Esc、切页、关窗和重复点击均安全。显式确认仅清选定类型，记录开关不变，慢写不覆盖较新清空操作，失败可重试 | `ui/settings.slint` `features/clipboard-history.md` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md) |

## 进程内图像历史

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| H-10 | 标注工具条和托盘进入图片历史。静态、长图与导入图有各自来源 | 保留只在成功输出后记录的逻辑身份 | 复制、保存、贴图首帧成功后才产生记录。单纯开文件、关闭未输出、取色、OCR、录屏、桌面标注导出均不产生。重复成功更新同一来源并置顶，同路径重新打开为新来源。失败和过期结果不能覆盖新版 | `domain/image_history.rs` `lexift-app/src/screenshot_history.rs` `features/image-history.md` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[原生通过](../scrolling-picture-results.md)、待验 |
| H-11 | 缩略图、类型、最后尺寸和输出时间、右侧等比预览，列表键鼠访问 | 保留单个辅助窗与命令可用性 | 单击选中、上下键、双击或 Enter 编辑、Esc 关闭，拖动、调宽和窄屏操作。按来源保留当前项，重排后旧版本操作无效。编辑忙时只浏览和删除，采集等冲突阶段撤下窗口，不因输出成功自动激活 | `bridge/image_history.rs` `ui/image-history.slint` `releases/screenshot-image-history.md` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、待验 |
| H-12 | 直接复制、保存、贴图、删除及全部清除 | 保留成品与可编辑资源分离 | 核对直接输出分辨率和透明像素，JPEG 历史保留压缩前成品。单删和确认清空不删已保存文件或关闭活跃贴图。异步输出与删除、同源替换交错不复活过期记录，失败可重试 | `image_history/workflow.rs` `domain/image_history.rs` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、待验 |
| H-13 | 重新编辑保留对象、裁剪、显隐、方向、颜色和尺寸 | 保留新编辑会话与完整底图边界 | 矩形静态记录只保留实际输出区域和必要效果采样，长图和导入允许扩大裁剪。负原点、异形透明、旋转标注、重启前多次输出。恢复清空旧撤销／选择，保留对象身份，右键切换标注可见。未输出关闭不写回，不更新 R | `annotation/history_editor.rs` `domain/image_history.rs` `features/image-history.md` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[环境未覆盖](../style-save-results.md)、待验 |
| H-14 | 图片历史最多 20 条和 512 MiB，资源按唯一分配计费 | 保留有界内存与引用生命周期 | 构造共享底图、多预览、超限单项及超限同源替换。包含原图、文档、采样、成品、预览与 UI 副本。按最近成功顺序淘汰。超限通知且同源旧记录仍可用。释放历史所有权不破坏活跃贴图／编辑，重启为空 | `domain/image_history.rs` `image_history/thumbnail.rs` `releases/large-image-performance.md` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[实际失败](../style-save-results.md) |
| H-15 | R 和 Shift+R 浏览最近成功选区，100 条、32 MiB | 保留几何、布局和异形遮罩，区别于冻结画面 | 手绘、多边形、多窗口、加减含孔洞与抗锯齿。更换桌面标尺再复用，保留几何但使用当前画面。屏幕顺序或仅 DPI 改变不误判，物理范围不符跳过。首尾停止，不响应拖动和按键重复，取消失败无新增 | `domain/screenshot.rs` `releases/screenshot-region-history.md` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[原生通过](../scrolling-picture-results.md)、[实际失败](../style-save-results.md)、[环境未覆盖](../style-save-results.md)、待验 |
| H-16 | 逗号／句号切换进程内冻结画面，100 帧和 512 MiB | 保留整帧历史与区域记录独立 | 同一张静态截图成功输出后保存原冻结像素及窗口范围。浏览旧帧恢复选区，用 R 替换几何，输出来自当前显示帧。回到最新清旧选区，旧帧禁止捕获实时源。验证布局不符、共享缓冲计费、淘汰、过期反馈、退出清空 | `lexift-app/src/screenshot_frame_history.rs` `features/screenshot-mode.md` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[原生通过](../scrolling-picture-results.md)、[环境未覆盖](../style-save-results.md)、待验 |

## 证据边界

文字历史、命令记录、可编辑图片、冻结屏幕、选区几何、各文档的撤销栈及最后一张关闭贴图是七个不同生命周期。退出重启时只验证前两项的约定存储，不能把某一处“清空”扩大到其他数据。旧版默认关闭历史的原生检查曾遇到意外已有记录，须在干净的隔离用户或测试存储中重做，不清日常用户数据。
