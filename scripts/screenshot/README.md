# 双屏物理截图与实际输出

使用与[框选翻译](../recognition/README.md)相同的本地 OCR 归档与 `freeze.exe`。桌面操作仅可串行，来源必须是双屏合成窗口。主程序禁止读取其它窗口。需要 100% 和 125% 两屏左右相邻。

```powershell
cargo build --release -p lexift-next --bin lexift-next --features native-tests --locked
$binary='target/release/lexift-next.exe'
$packages='target/m9/ocr/<校验批次>/packages'
pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $binary -Archives $packages -Check
pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $binary -Archives $packages -Language zh
pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $binary -Archives $packages -Language en
```

原生热键、窗口布局、UIA 控件、按键鼠标、手势、聚焦和多屏交接使用实际 Windows 会话。脚本断言截图成品在系统剪贴板和原生保存窗口之前分流到测试目录的 PNG，再由 GDI+ 独立解码，OCR 复制目标对比合成原文摘要。未验证真实图片粘贴、系统保存对话框、其它屏幕排列或其它图形驱动。证据保留在 `target/m10/screen/<UTC>`。
