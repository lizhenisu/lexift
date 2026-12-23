# Lexift Next

面向 Windows 的桌面效率工具。用一个快捷面板处理选中文字、剪贴板内容和屏幕画面。应用采用 Rust、GPUI Kit 与 Lucide。

**当前是开发分支。** 已有独立试用包和 Windows 原生验证记录。正式候选仍在联调，保留旧版安装与数据。各场景的通过范围、首轮异常及尚未覆盖的条件见[十二类功能对照](.agents/work/parity/README.md)。

## 第一次使用

在「设置 → 通用」中可即时切换简体中文和英语。翻译目标与 OCR 识别语言分别设置。

启动后应用驻留在通知区域。按 **Alt+Space** 打开快捷面板，或右键通知图标进入设置。输入命令名称、拼音或首字母，用方向键选择，按 Enter 执行。Esc 先清空搜索，再关闭面板。找不到某个操作时，检查当前是否有它需要的文字选区、图片或贴图窗口。

| 要做的事 | 默认入口 |
| --- | --- |
| 查找命令、改设置、打开使用指南 | Alt+Space |
| 翻译选中文字 | Alt+X |
| 框选屏幕文字并翻译 | Alt+T |
| 截图，进入长截图或录制 | Alt+S |
| 使用自定义截图 | Alt+1 |
| 进入或退出桌面标注 | Alt+A |
| 录制时暂停或继续 | Ctrl+Alt+F9 |
| 结束录制并预览 | Ctrl+Alt+F10 |

正在运行的旧版或其他软件可能已经占用快捷键。在设置的「快捷键」页检查实际状态，使用指南显示生效的按键。关闭普通窗口后程序继续运行。要完全退出，可在面板搜索「退出」，也可使用托盘菜单。录制或编辑视频时先完成保存或明确放弃。

## 常用流程

- **文字。** 在原应用选中文字，再调出面板。可统计字数、复制为纯文本、去除首尾空白或创建文字贴图。划词工具条需单独开启。无法自动获取时，按面板提示选择获取方式。
- **翻译与文字识别。** 在设置中选择翻译服务、目标语言和可用模型。在线服务需要向对应服务提交待翻译文本。OCR 资源可单独安装，图片识别在本地执行。识别与翻译的服务需求不同。
- **图片。** 截图后可标注、复制、保存或贴在屏幕上。面板中的「打开图片」进入独立编辑器。「管理贴图」可处理多个窗口。打开了鼠标穿透时，可在面板中恢复交互。
- **录制。** 在截图选区中选择录制，检查区域、帧率和声音选项。结束后可预览、调整片段和画面范围，再导出 MP4 或 GIF。
- **历史。** 最近命令、剪贴板历史和图片历史分别管理。最近命令只记成功执行的命令 ID 和时间。文字历史需明确启用。共享设备上请先检查历史选项，再处理私人内容。

## 构建与验证

Windows x64 需要仓库指定的 Rust 工具链、MSVC 和 Windows SDK。下面的命令在仓库根目录执行。测试专用特性与发行构建分开。

```powershell
node scripts/check-workspace.mjs
node .agents/scripts/verify-agent-notes.mjs
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --release --locked
cargo build --release --locked -p lexift-next --bin lexift-next
```

运行 `target/release/lexift-next.exe`。原生测试使用隔离配置和专门的构建，独占键盘或鼠标的用例串行运行。不要批量执行所有被忽略的测试。安装包、升级、卸载和共存按[执行记录](.agents/work/README.md)逐项核验。

- [工程规范](AGENTS.md)与[决策记录规则](.agents/notes/README.md)
- [重构计划与 M0～M7 目标](.agents/notes/proposed/architecture/2026-12-14-lexift-next-gpui-kit.md)
- [独立试用包的验证范围](.agents/work/m7-results.md)与[系统入口和性能](.agents/work/system-results.md)
- [依赖、许可及程序文件检查](scripts/distribution/README.md)

新版在独立工作树的 `rewrite/gpui` 分支开发。旧版参考基线是 `v0.0.1-rc.18`（`93921ed`）。两套源码、构建目录和用户数据相互独立，Git 对象及分支引用共享。使用 `git worktree list` 核对目录，不在旧工作区执行新版构建。
