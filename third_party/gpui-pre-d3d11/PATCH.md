# GPUI D3D11 的面板设备选择

来自 [gpui-pre-d3d11 0.3.16](https://crates.io/crates/gpui-pre-d3d11/0.3.16)。发行清单中的上游 [Zed gpui_d3d11](https://github.com/zed-industries/zed/tree/344bcda06a42124147911e689684d48a8853ef6b/crates/gpui_d3d11) 提交为 `344bcda06a42124147911e689684d48a8853ef6b`。压缩包 SHA256 为 `12b6dcd2d72f51b62968b5824ffd44bc14ad6de8ee5c4dcf24e35f2d8c72942c`。沿用 [Apache-2.0](LICENSE-APACHE)，构建使用工作区锁文件。

## 本地修改

- [Cargo.toml](Cargo.toml) 仅在 Windows 引用无平台依赖的 [lexift-rendering](../../crates/rendering/src/lib.rs)。GPUI Kit 仍是应用的 UI 入口。后端无法访问命令、配置或业务逻辑。
- [directx_devices.rs](src/directx_devices.rs) 只在无图形会话的面板同步初始化期间尝试 [EnumWarpAdapter](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgifactory4-enumwarpadapter)。查验软件标志、设备和即时上下文，任一步不可用均走原有枚举。选择随作用域退出，不改全局环境、设备顺序和其他线程。
- [gpui_d3d11.rs](src/gpui_d3d11.rs) 为新窗口按会话选择设备。首次普通窗口要求原有适配器策略，建立失败继续使用可用的面板设备，不逐帧或逐窗口重试。新旧渲染器仍共享一套丢失通知。[directx_renderer.rs](src/directx_renderer.rs) 只为正在使用的设备保留强引用。切换后旧设备通过弱引用并入监视，最后一个原面板释放时不再驻留。恢复沿用原有延迟和窗口广播，再切换渲染器持有的设备。

- [directx_renderer.rs](src/directx_renderer.rs) 对仅使用软件适配器的面板保留当前尺寸上限内的绘图表面。仅 DirectComposition 路径、宽度不变、高度不超出已有缓冲且原面积最多 2,097,152 像素时复用。按物理视口绘制，完整清除缓冲，读回仅限客户区。宽度改变、超出上限、设备重建和后续常规窗口走原有路径。尝试缩小 DXGI 源矩形会导致拉伸，不能代替视口裁切。

## 验证和撤除

升级时比对新发行包及设备监视、恢复与帧线程，优先采用上游支持的等价策略。对照无图形启动、仅面板、从面板进入常规窗口及多窗口退役，测量两屏输入、渲染、内存和显存。用 [adapters.ps1](../../scripts/resident/adapters.ps1) 从实际渲染器核实软件标志，并核对录制、截图、透明叠层、视频预览与退出。去掉覆盖时同步处理应用会话选择、锁文件、审计摘要和发行声明。
