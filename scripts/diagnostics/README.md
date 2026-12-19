# Windows 本地故障记录验证

在 Windows 双屏桌面中串行运行，使用显式启用 `native-tests` 的 Release 副本和构建时记录的 SHA256。程序必须在本工作树的 target 目录内。预检核对路径、摘要和原生辅助依赖。测试期间会操作受控设置窗口与快捷面板，Alt+Space 必须可用。

```powershell
pwsh -NoProfile -File scripts/diagnostics/run.ps1 -Binary $testHost -Sha256 $expected -Check
pwsh -NoProfile -File scripts/diagnostics/run.ps1 -Binary $testHost -Sha256 $expected
```

普通会话不产生文件。注入后台入口错误后，在设置中重试、验证实际注册、唤出面板、关闭和退出，核对类型和计数。再分别预置五份不属于本程序的合成文件和五份禁止共享的文件，检查功能仍可恢复、内容逐字节保留、无残留暂存文件。各次启动从独立的测试身份读取配置，验证会话放在 target/preferences 下，合成用户目录位于 target/m3/profiles。保留首次失败证据。

测试不写入真实剪贴板。panic、队列饱和、轮转上限、清理与回滚由 Rust 测试单独覆盖。只有已安装报告器的进程才会记账，系统强制终止时无法保证落盘。参见[应用代码](../../crates/app/src/diagnostics.rs)和[存储约束](../../crates/storage/src/diagnostics.rs)。
