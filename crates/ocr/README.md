# 本地 OCR 内核

`lexift-ocr` 负责本地推理和资源管理，不依赖图形界面、系统剪贴板、翻译服务或 Python。Windows x64 通过按需安装的 PaddleOCR 模型与 ONNX Runtime 1.22.0 使用 CPU 识别。其他目标保留数据模型与接口，本地推理返回 `Error::Unsupported`。

## 宿主调用

同一应用数据根创建一个 `LocalOcr::new(root)`，传入 Lexift Next 下专用的 `ocr` 绝对目录。克隆共享同一个执行槽。所有可能访问磁盘、联网、运行模型或释放模型的工作都在后台运行。界面依据请求 ID、窗口实例和来源身份决定应否接纳结果。

1. 启动时调用 `cleanup_pending()`。首次检查用 `resources()`，用户刷新时用 `refresh()` 重新校验。上述方法不联网。
2. 触发识别前，用 `Strategy::from_settings(language, interface, korean_auto)` 固定本次策略。None 跟随界面，`Some("auto")` 自动，其他取 [12 个指定语言代码](src/policy.rs)。自动加入韩文默认为关。手选韩语只用韩文模型，其他指定语言只用通用模型。每个请求独立决定模型，不改翻译设置。
3. `Resources::required(strategy)` 给出最先缺失的包。优先解决基础包，再处理可选韩文扩展。待删除和损坏状态要单独展示。只有用户明确确认后才调用 `download()` 或 `install()`。网络下载使用自己的短时 Tokio 运行时，需在未进入其他异步运行时的后台线程调用。
4. `Progress.stage` 依次为 `Transfer`、`Verifying` 和 `Installing`。最后一次回调表示即将启用，成功以返回值为准。回调应只做有界投递。下载取消会中断停滞的网络响应，启用后不会按迟到取消撤销已完成的事务。安装完成后由用户再次触发识别。
5. `recognize(width, height, rgba, strategy, cancel)` 接收紧凑行序、直通 RGBA 原始物理像素。透明像素合成到白底，超过 4,000 万像素或字节数不符时拒绝。结果保留物理行序，未检出文字、拼接不完整、模型错误和取消各有独立错误。每次开始、分块、推理和解码阶段检查取消，推理调用本身结束后才能交还当前批次。
6. 资源变更和推理互斥，忙时立即返回 `Busy`。关闭韩文时调用 `release_korean()`，最后一次任务结束后由应用按 120 秒空闲期限调用 `release()`。执行中提出释放请求会合并，并在当前任务结束时生效。完整释放会清除检测与两个识别会话和校验缓存。下一次识别会重新验证并加载。

## 文件与运行库

- [公开 OCR v1 资源](https://github.com/lizhenisu/lexift/releases/tag/ocr-v1) 分为 [基础包](src/assets.json) 和 [韩文扩展](src/korean-assets.json)。客户端内置确切压缩包与逐文件长度、SHA256、白名单、版本和兼容性。发布页中的预发布标记属于资源版本。
- 只用应用内部确定的文件名写入随机暂存目录，包含许可和声明。校验通过后在同一卷启用。已可用的同版本目录不会被替换。修复损坏版本失败时尝试归还旧目录。对未知文件、链接或重解析点拒绝继续删除或覆盖。
- 包状态缓存仅存在于进程内，依据清单文件、目录、大小、创建和修改时间判断失效。会话首次使用时单独对将要加载的 DLL、模型、字典字节再次验哈希。模型从内存载入，禁用遥测。结果、输入和个人路径不写入诊断。识别张量在任务结束时清空。
- 运行库以经过验证且锁住的文件句柄取得最终绝对路径，用 [LoadLibraryExW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryexw) 限制导入项的搜索位置，再以 [ort::set_api](https://docs.rs/ort/2.0.0-rc.10/ort/fn.set_api.html) 安装固定版本的接口表。日志接收器为静态无状态函数。更新 ort 版本时应同时重新核对加载方式、日志回调生命周期与资源包 API 版本。
- `remove(Korean)` 仅删除韩文包。`remove(Base)` 联动韩文扩展。若该根的 DLL 已加载，先持久化待删除标记并禁用推理和下载。下一进程清理成功后移除标记。若文件被占用或目录包含其他文件，保留受影响目录和标记以便重试。
- ONNX Runtime 的 x64 DLL 仍导入 MSVCP140、MSVCP140_1、VCRUNTIME140、VCRUNTIME140_1、UCRT 与系统组件。主程序静态链接 CRT 不包含这些动态导入。模块缺失时返回 `MissingRuntime`，可检查 [Microsoft 官方运行库说明](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170)。宿主不能静默更改系统组件。

## 识别流程

检测将 RGB 图按长边缩至不超过 960 像素，尺寸对齐 32。原图尺寸过于扁长时调整缩放轴顺序，限制浮点临时缓冲。高于 960 且高大于宽的长图按 960 高、192 重叠处理。按空间覆盖处理接缝，无法补全时整次失败。不同位置的重复文字不会去重。

识别从原分辨率裁行。同行边缘重叠的相邻词框会在高度、重叠和最大行宽均符合要求时联合识别。只合并相同归一化宽度的批次，采用 1、2、4 行，限制多行概率张量预算为 8 MiB。识别输入为 BGR。CTC 在同一遍扫描中检查分布、合并重复和排除空白。自动韩文策略在两个候选间按[固定校准参数](src/calibration.json)选取有充分空间与概率证据的韩文片段。

[测试脚本、证据与边界](../../scripts/ocr/README.md)记录真实模型、受控桌面与故障注入的不同验收范围。
