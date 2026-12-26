# 图片导入、编辑与导出

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 来源与视口

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| I-01 | 托盘及标注工具条打开单张文件，导入 PNG／JPEG | 保留独立编辑，按新规则进入任务栏和 Alt+Tab | 按实际编码验证，不信扩展名。测试透明 PNG、JPEG 八方向 EXIF、异常 DPI、伪格式、空文件、损坏、4000 万像素与编码 160,000,000 字节边界。取消不报错，原文件与正在用的文档不变，解码后焦点已外移不抢回 | `domain/image_import.rs` `windows/annotation_save/import.rs` `features/image-import.md` 计划 | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-02 | 托盘及标注菜单从剪贴板创建图片贴图 | 保留一次读取与完整像素 | 注册 PNG、DIBV5、DIB、BITMAP 顺序逐层验证。无 Alpha 按不透明，调色板、行对齐、倒序与掩码、头部和越界单测。复制系统数据后释放锁，原系统句柄可继续粘贴，无图或失败不替换桌面文档 | `windows/clipboard/image.rs` `lexift-app/src/image_import.rs` `releases/image-import.md` | [实际失败](../scrolling-picture-results.md)、[原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-03 | 长图结果、图片历史、文件共用独立编辑器 | 合并处理，按来源保留返回和历史规则 | 任务冲突、重复请求、替换窗口和取消旧导入。文件新开空栈，历史有对象无旧栈，长图延续当前操作。关窗恢复先前桌面工作，重进同一路径产生独立来源。名称和图片内容不进日志 | `annotation/image_editor.rs` `domain/image_import.rs` `features/image-import.md` | [实际失败](../scrolling-picture-results.md)、[原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-04 | 标题拖动与窗口调整、居中适应、点阵工作区、状态读数 | 保留物理像素视口 | 窄屏、跨 DPI、边缘及 90% 工作区上限。小图不放大，100% 时调整后一像素对一屏像素。调整窗口保留视口中心源点与倍率，状态不以打印 DPI 或逻辑坐标代替，最小化还原及任务切换能回同一编辑状态 | `annotation/image_viewport.rs` `releases/screenshot-image-viewport.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-05 | 左键平移，滚轮缩放，空格切浏览与上次工具，Ctrl+0 适应 | 保留鼠标锚点、细滚轮、焦点隔离 | 首轮工具、切回前一工具、0.1% 至 1000% 边界、每档约 1.15 倍且跨越 100% 停靠。平移 Esc 复原，失焦或丢捕获保留位置，输入框优先。视图变化不重采样全图或写历史，动作不误命中相邻像素 | `annotation/image_navigation.rs` `annotation/image_viewport.rs` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |

## 非破坏文档

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| I-06 | 编辑器复用全部适用标注、效果和撤销／重做 | 保留原图空间锚点 | 缩放及方向改变后绘制几何、文字、序号、水印、模糊和贴纸，检查命中、光标、输入法位置和输出图一致。实际拼音组字、提交、重开和取消，旋转小图后核对工具条间距。文字按创建时方向读，重新排版不移锚。笔刷轨迹不会因纹理局部朝向重复旋转 | `domain/annotation.rs` `annotation/editor_document.rs` `features/image-import.md` | [实际失败](../scrolling-picture-results.md)、[原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-07 | 裁剪创建、移动、八向调整、取消和应用，可继续扩大 | 保留完整源和范围外对象 | 负起点、反向、边界容差、不足一像素、半像素向外取整。草稿期间禁止输出和历史操作，失焦回本次手势前，取消不清重做。确认只裁最终成品，跨边缘效果一致。撤销或再扩回能看到原对象 | `domain/image_crop.rs` `annotation/image_crop.rs` `releases/long-image-crop.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-08 | 向左／右旋转 90°，按当前视图水平和垂直翻转 | 保留八方向合成及可逆几何 | 非对称角标、奇偶像素、镜像后裁剪、文字附带箭头、旋转后重做。独立计算八种映射并逐像素对应，输出尺寸和目标方向正确，四次旋转或两次同轴翻转回原图无累计误差 | `domain/image_transform.rs` `annotation/image_transform.rs` `releases/image-editor-transform.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-09 | 图片或空白处右键、菜单键及 Shift+F10 调色 | 保留灰度、反色、亮度和对比度九档、恢复原色 | 亮度和对比度从 −100 到 +100、步长 25。恢复仅清四种色变，裁剪、方向、倍率和隐藏标注不变。取消菜单不触发画布手势，候选失败不清重做。用彩色色阶和半透明输入，确认控制层、文字输入和工具条不被变色 | `domain/image_color.rs` `features/image-editor-colors.md` `releases/image-editor-colors.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-10 | 右键等比调整实际像素尺寸，恢复 1:1、应用／取消 | 保留独立于浏览倍率和保存预览的文档操作 | 宽高任一为主输入，Tab、Enter、Esc、失焦、标题拖动。最小 1×1，零、负数、非整数、超限、溢出给原因。未编辑直接确认保留原精确有理倍率，旋转交换宽高，扩大裁剪过预算不偷偷降低倍率 | `domain/image_resize.rs` `annotation/image_resize.rs` `features/image-resize.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-11 | 按分辨率变更后的尺寸解释新笔宽、字号、圆角等长度 | 保留投影和原始文档单位 | 用非整数比例和负原点变换，比较预览、选择参数、编辑命中、文字框与原图逆映射。撤销尺寸、转为贴图、历史重开恢复实际状态。同值和取消不产生新步骤 | `domain/image_resize.rs` `features/image-resize.md` `releases/image-resize.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-12 | 裁剪、方向、色变、尺寸、对象和撤销栈一致提交 | 保留一次有效操作一个历史事务 | 同一文档依次标注、裁剪、转向、调色、缩放并逆序撤销再重做，逐步比对所有输出与命中。取消、无变化、失败、关窗和延迟回复不留下错误标记或覆盖替代实例。确认成功前仍可看到旧画面 | `domain/annotation.rs` `annotation/image_editor.rs` `features/large-image-performance.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |

## 成品和性能

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| I-13 | 复制、PNG／JPEG 保存、贴图、OCR、图片历史恢复 | 保留同一确认成品和不同输入范围 | 完整合成 → 裁切 → 方向 → 灰度 → 反色 → 对比度 → 亮度 → 重采样。OCR 去新增标注，另存 JPEG 最后白底。逐项对照完整范围与原始位置，画布视口外内容不丢，历史保留原底及可编辑参数，不覆盖 R | `domain/image_color.rs` `domain/image_resize.rs` `features/image-editor-ocr.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-14 | 预乘 RGBA 色变与无损链路 | 独立参考实现核像素 | 以 Alpha 为上界，灰度按 54、183、19 权重除 256，反色按 Alpha 减通道，对比度绕预乘中灰增益，亮度按 Alpha 比例加偏移。零透明归零，核对每步舍入，重复切换不累积误差。比较 PNG 解码直通值和重新预乘后的可见色 | `domain/image_color.rs` `features/pin-interaction.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-15 | 缩小面积加权、放大像素中心双线性、1:1 复用 | 保留全分辨率和行级可取消处理 | 质数宽高、棋盘、细线、透明边缘和单像素。独立算法逐通道对比，半覆盖舍入与 Alpha 同步。复制、贴图和保存均基于确认成品。写入失败、取消或文件锁定不改原文件，可重试 | `domain/image_resize.rs` `windows/annotation_save.rs` `releases/image-save-formats.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| I-16 | 大图预览复用与关窗取消 | 保留单工作者一运行一最新待处理、可重建缓存最多 32 MiB，预检 512 MiB 预算 | 1、8、20、40 MP、600×16000 与 600×32768，每种测 1:1、半尺寸与浏览。分开记录排队、计算、上屏、取消、交互响应、工作集、私有字节、GPU。连续快速编辑不饿死当前呈现，超缓存不降画质，关闭无阻塞且引用最终释放 | `annotation/large_image_performance_tests.rs` `features/large-image-performance.md` `releases/large-image-performance.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |

## 证据边界

旧专项中 20 MP 半尺寸反馈 CPU 路径 P95 约 52.30 ms，首次从托盘打开至实际画面中位数约 1785 ms，P95 约 1852.3 ms。40 MP 半尺寸属于算法压力测试。旧版 600×32768 有原生导入失败记录，成功打开的原生长图压力样本是 600×16000。独立编辑器与贴图编辑器的倍率上限策略不同，不能把前者的 1000% 上限写进后者。
