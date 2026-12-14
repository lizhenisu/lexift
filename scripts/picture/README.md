# 图片样本与资源验证

在 Windows PowerShell 7.4 或更高版本，从工作树根目录运行。只创建本次独占的合成文件和命令行测试进程。脚本不需要打开桌面窗口、文件对话框或系统剪贴板。

~~~powershell
cargo fmt --check -p lexift-picture
cargo clippy --locked -p lexift-picture --all-targets -j 4 -- -D warnings
cargo test --locked -p lexift-picture -j 4
cargo test --locked --release -p lexift-picture -j 4
pwsh -NoProfile -File scripts/picture/check.ps1 -MeasureLarge
~~~

[验收断言](../../crates/picture/README.md)覆盖图片、贴图与存储操作。[夹具](../../crates/picture/examples/picture_fixtures.rs)依次标注、裁剪、顺时针转向、反色、缩小一半，再完整撤销和重做。生成 6 张 PNG 和 1 张 JPEG。独立系统 GDI+ 解码后，以逐像素逆映射及单独的预乘反色算式核对 PNG，核对 JPEG 尺寸和有损色差。原始、撤销和重做文件按 SHA256 比较。视口读数验证放大后的局部画面，OCR 样本核对剔除标注后的识别输入。

资源矩阵对 1、8、20、40 MP 和两种 600 px 宽的长图分别启动一个无窗口工作进程。内存检查点要求原图和全尺寸结果同时保留。随后测量五次视口更新、半尺寸重采样、显式预取消、缓存字节和最后一个来源引用释放。每次先记录合成帧就绪时的私有字节和工作集峰值，此后约每 8 ms 补采。采样值不能作为完整峰值上限。8000 × 5000 的半尺寸转换按现有 512 MiB 预检预算拒绝，必须保留 1:1 原图，不能改变倍率或降低画质。测试不测量 GPU、真实交互或用户文件读写延迟。

日志及图像仅在 target/m12 下。新文件通过同目录独占临时文件及硬链接发布，避免覆盖刚出现的同名文件。目标卷不支持硬链接时新建操作会失败并清理临时文件。确认覆盖时复核时间、文件大小、SHA256 与文件锁，其他程序绕开文件锁并在最后检查与换名之间替换目录项的竞争条件不能完全排除。
