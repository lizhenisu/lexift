# OCR 与本地资源

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 输入与结果

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| O-01 | Alt+T 框选翻译，OCR 服务独立启停，默认开启 | 保留，新增面板直达 | 停用后新任务被拒绝，正在识别的任务保留原策略，快捷键、语言与模型不丢。缺包时定位到设置，不触发下载。完成后不自动抓屏。标注进行中不得启动冲突框选 | `domain/ocr.rs` `features/ocr-translation.md` | [原生通过](../m9-results.md)、[环境未覆盖](../m9-results.md) |
| O-02 | 先冻结多屏再显示遮罩，拖动释放识别，点击空面积继续等待 | 保留一次性捕获和取消 | 跨 100%／125%、负坐标、非矩形屏幕间隙测试物理像素，间隙补白，检查首帧无黑屏、旧影或悬浮控件。Esc、右键、再次热键分别取消。释放前清空、换屏或任务替换不读旧图 | `windows/ocr_capture.rs` `lexift-ui/src/ocr/selection.rs` `releases/ocr-first-frame-validation.md` `features/region-selection.md` | [原生通过](../m9-results.md)、[环境未覆盖](../m9-results.md) |
| O-03 | 框选原文进入翻译弹窗 | 保留识别与翻译分开的失败语义 | 用本地文字夹具校验原文、行序与目标语言。空白和识别异常不调用翻译，服务失败原文仍能编辑。取消、关闭所属窗口、再次捕获后旧 OCR 不能提交网络请求，纯识别路径应无网络流量 | `domain/ocr.rs` `lexift-app/src/ocr.rs` | [原生通过](../m9-results.md)、[环境未覆盖](../m9-results.md) |
| O-04 | 矩形截图和图片贴图都能直接复制或查看识别结果 | 保留两条路径及结果窗口 | 直接复制比对真实剪贴板，查看时序号不变。截图成功后避免原工具条遮挡，关闭贴图后结果仍可用。鼠标拖选、Shift+方向键、Ctrl+A／C、Tab 激活复制全文、Esc 关闭，验证 UTF-8 选择边界、换行、失败后重试，后台完成不抢焦点 | `bridge/ocr_result.rs` `ui/ocr-result.slint` `releases/ocr-result-window.md` `releases/screenshot-ocr.md` | [原生通过](../m9-results.md)、[自动化通过](../m9-results.md)、[实际失败](../m9-results.md)、[环境未覆盖](../m9-results.md)、待验 |
| O-05 | 异形截图 OCR 使用确认遮罩，输出后保留上下文 | 保留专有返回路径 | 分别构造多窗口、多边形、自由手绘、加减孔洞。遮罩外及透明部分不识别，半透明区域按白底处理。两种输出、关闭、取消和故障都保留选区及标注。历史和 R 记录不变 | `domain/screenshot_mask.rs` `releases/screenshot-masked-ocr.md` | [原生通过](../m9-results.md)、[实际失败](../m9-results.md)、待验 |
| O-06 | 贴图右键识别，不含新加标注和装饰 | 保留有界替换和被动反馈 | 普通与编辑态、旋转翻转、确认裁剪、颜色、透明度和缩放分别比较输入像素。识别暂停冲突编辑，允许浏览，拖动结束后再恢复。对同一贴图去重，另一贴图替换迟到任务，成功只复制一次，错误不写入 | `lexift-app/src/image_ocr.rs` `releases/pin-image-ocr.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、[原生通过](../m9-results.md)、待验 |
| O-07 | 长图、文件及历史恢复编辑器支持识别并复制 | 保留独立编辑器，不自动翻译或关窗 | 对照确认范围、方向、实际尺寸和颜色计算识别底图。文字或参数先收尾，裁剪草稿和输出期间拒绝。识别时可缩放平移，Esc 只取消识别，结束恢复工具。历史、R、撤销、视口不变，过期结果无提示或写入 | `domain/editor_ocr.rs` `features/image-editor-ocr.md` `releases/image-editor-ocr.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、[原生通过](../style-save-results.md)、待验 |

## 语言、精度与性能

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| O-08 | 自动、跟随界面、12 种指定语言，韩文自动识别独立开关且默认关闭 | 保留识别与翻译语言分离 | 逐一枚举简繁中文、美式和英式英语、日语、韩语、德语、法语、西班牙语、意大利语、葡萄牙和巴西葡语。默认路径无需韩文扩展，不加载韩文会话。缺扩展时手动韩语及开启韩文自动模式在捕获前停止，保存失败可重试。识别中换语言仅影响新任务 | `domain/ocr.rs` `ocr/model_policy.rs` | [原生通过](../m9-results.md)、[环境未覆盖](../m9-results.md) |
| O-09 | 本机 PaddleOCR 检测、按原分辨率裁行、兼容 ONNX CPU 推理与 CTC 解码 | 保留本地路径，验证真实模型输出 | 核对字典和输出维度、宽度、BGR 预处理、非有限值。相同归一化宽度按 1、2、4 行成批，比较逐行正文与原顺序，预算不足回退，过大输入明确拒绝。连续多任务后空闲退役，再调用重载 | `ocr/inference.rs` `ocr/recognition.rs` `releases/ocr-extension-validation.md` `releases/ocr-validation.md` | [原生通过](../m9-results.md)、[环境未覆盖](../m9-results.md) |
| O-10 | 纵向长图分块，重叠处按空间去重而非正文去重 | 保留，整图不完整时禁止部分成功 | 跨 960 像素边界，192 像素重叠与不足一块的尾部，重复文字位于不同坐标应保留。接缝残缺补检仍不完整则整次失败。4000 万像素边界内外、取消及峰值内存分开记录 | `ocr/tiles.rs` `features/ocr-translation.md` | [自动化通过](../m9-results.md)、[原生通过](../m9-results.md)、[环境未覆盖](../m9-results.md) |
| O-11 | 双候选校准与混合文字识别 | 保留独立校准集与测试集 | 按脚本重建 51 张校准、57 张验收图，校准不见测试标签。报告整体字符错误率、韩文混排、短字符、无空格、标点、字号和模糊分层。另用未参与校准的自制桌面、长图和真实屏幕夹具。与同机旧版比较，禁止只看是否有返回 | `ocr/calibration.json` `scripts/validate-ocr-auto.py` `releases/ocr-auto-validation.md` | [自动化通过](../m9-results.md)、[原生通过](../m9-results.md)、[实际失败](../m9-results.md)、[环境未覆盖](../m9-results.md) |
| O-12 | 首次加载、复用、文件变更和卸载推理资源 | 保留校验缓存的适用边界 | 单行、十行、28 行、长短混排各测冷、热和连续重复，单列资源检查、推理、界面和翻译。记录 CPU、峰值工作集、私有字节与空闲两分钟后的会话释放。文件变化后重新校验，加载 DLL 和会话分别计量 | `ocr/inference.rs` `ocr/resources.rs` `releases/ocr-extension-validation.md` | [原生通过](../m9-results.md)、[环境未覆盖](../m9-results.md) |

## 资源安装与退役

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| O-13 | 资源页独立显示基础和韩文扩展的版本、下载量、磁盘大小、状态、刷新 | 保留按需管理，新版目录隔离 | 开页或切语言不联网。基础含检测、识别、字典、运行库和许可，韩文只有扩展及许可。拒绝缺基础和版本不匹配，单独操作不污染翻译目录。真实程序无需开发环境或 Python | `lexift-ui/src/ocr/provider.rs` `ocr/assets.json` `ocr/korean-assets.json` | [原生通过](../m9-results.md)、[环境未覆盖](../m9-results.md) |
| O-14 | 确认后下载，进度、取消、校验和启用 | 保留原子启用，另验安装源可达性 | 受控 HTTP 断流、挂起、大小与哈希篡改、少文件、多文件、解压路径越界、磁盘不足、版本不兼容，均保留旧可用版。取消终止请求，旧进度不回填。另以候选包在空环境验证真实可用的资源来源，不能只测本地 HTTP | `ocr/resources.rs` `scripts/build-ocr-resources.py` `releases/ocr-provider-validation.md` | [原生通过](../m9-results.md)、[环境未覆盖](../m9-results.md) |
| O-15 | 单独删除韩文，删除基础时联动扩展，运行库占用需延迟清理 | 保留明确确认及失败恢复 | 框选、识别或资源操作中禁止竞争删除。未加载时即时删除，已加载时记录待删除状态，重启前禁用相关任务，重启先清理。故障保留标记可重试。用临时链接、junction 和旁路目录夹具确认不删除其他版本或用户数据 | `ocr/resources.rs` `features/ocr-translation.md` | [原生通过](../m9-results.md)、[环境未覆盖](../m9-results.md) |

## 只读核验与证据边界

2026-12-14 在旧工作树的忽略目录核对了两套非用户资源。基础包 v1 的 ZIP 为 28,579,850 字节，内含 8 项共 41,213,107 字节。韩文扩展 korean-v1 的 ZIP 为 8,332,170 字节，内含 3 项共 13,467,974 字节。两包的整包和逐文件长度、SHA256 都与标签中的清单一致。只读取压缩流，没有安装、加载 DLL、上传或检查生产地址。旧文档 v3 是前期试验编号。下载地址曾记录为待发布，正式候选须核对分发许可、通知和实际可用性。

依据脚本命名核对了全部 108 个旧版合成图文件，抽看简中、无空格中韩混合与模糊韩文样本。早期自动识别报告在 57 张合成验收图上记录整条链路字符错误率 0.73%，混排子集约 4.76%。模型拆分后的历史测量中，单行冷／热约 291／46.8 ms，28 行约 3481／3809.9 ms，来自开发构建的独立进程。以上均不能代替本次两版相同 Release 夹具对照。
