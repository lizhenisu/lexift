# Windows 安装包

以 PowerShell 7.4、Rust MSVC、含 x64 mt.exe 的 Windows SDK、x64 Windows 及 NSIS 3.09 Unicode 构建。在新版根目录执行。必要时通过 `-MakeNsis` 给出编译器绝对路径。编译器应附带同目录 COPYING 和标准 MUI2、nsDialogs、System、nsExec。

```powershell
pwsh -NoProfile -File scripts/package-windows.ps1 -Previous 0.1.0-alpha.0 -LanguageProof
```

- 普通版本静态链接 VC 运行时，重映射构建机路径。只编译应用和临时安装助手。脚本核对版本、哈希、授权和诊断标志，生成应用与助手的[联合许可声明](../../scripts/distribution/README.md)。使用 zlib 压缩并附 NSIS COPYING。
- 应用清单以 GPUI Kit 嵌入的权限与缩放设置为基础。只在独立的未签名打包副本上用 [Windows SDK 的 mt.exe](https://learn.microsoft.com/en-us/windows/win32/sbscs/mt-exe) 合并[长路径声明](long-paths.xml)。`manifest-audit.json` 记录原始 Cargo 程序、最终安装载荷、清单及合并工具的摘要。程序区段、图标、版本、用户权限、DPI 及其余清单设置逐项复核。系统的[长路径策略](https://learn.microsoft.com/en-us/windows/win32/fileio/maximum-file-path-limitation)仍会影响部分 Win32 接口。程序不会更改系统策略。
- 每轮证据在 `target/m7/packaging/<UTC>/`。current 包含安装包、单文件校验和、清单与普通程序副本。带 proof 后缀的包仅固定安装器语言，检查中英文向导。previous 为仅改变版本号的独立构建，用于同 ID 升级检查。它不是旧 Lexift 包。
- 使用[安装验证脚本](../../scripts/installation/README.md)先核对隔离条件，再对同一份安装器实际验证。保留原字节、SHA256、版本信息和未覆盖环境。每次重新编译都要重新验证。
- 通过 `-PublishLocal` 将普通安装器和相邻的 `.json`、`.sha256`、`.source.json` 文件写入 `dist/` 的空闲名称。所有指定的安装器均生成后才开始本地分发。保留每个语言版本单独的 NSIS 日志。发布以前保持已有试用包和用户文件不变。此选项不签名、不打标签、不上传，不代表已通过安装验收。
- [构建输入和本地分发](../../.agents/notes/implemented/process/2026-12-25-local-setup-provenance.md)还需要 Git 工作树和 Python 3.11 以上。对 `target/m7/packaging/` 下本轮目录名执行 `python -I -B scripts/distribution/source.py check <UTC>`，检查当前版本与源码、安装器及记录是否一致。输入范围内有未提交改动时，`inputs_clean` 为假，不可将该包归为记录中的原始提交。此前的试用包不补造记录。

默认安装位置为当前用户的 `Programs/Lexift Next`。启动时按 Alt+Space 唤出，右键托盘图标可打开设置和退出。运行时拒绝升级和卸载。卸载默认保留应用数据。勾选清除或对卸载器明确指定 `/S /DELETEUSERDATA` 时，尝试清除已识别的偏好、最近命令、剪贴板历史、翻译配置及其凭证和已核验的 OCR 资源。保留导出的图片、视频、其他未知文件和旧版数据。切换目录、启动项迁移、回退和已知限制参见[部署决策](../../.agents/notes/implemented/architecture/2026-12-14-user-install-transaction.md)。

安装器助手错误码 10 表示应用正在运行，11 表示路径不可用，12 表示文件或登记归属不明，13 表示禁止降级。14–17 分别表示文件写入、注册表、快捷方式或输入无效。18 表示数据校验或清除失败。安装器本身也可能返回 1 表示用户取消，或 2 表示安装失败。卸载器正常运行时会启动临时副本，需等真实对象退出后再检查文件与登记。
