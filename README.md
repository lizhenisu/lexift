# Lexift Next

面向 Windows 首发的跨平台桌面效率工具。采用 Rust、GPUI Kit 和 Lucide，围绕后台常驻、智能快捷面板和独立功能窗口设计。

## 开发入口

- [重构计划与 M0～M7 验收条件](.agents/notes/proposed/architecture/2026-12-14-lexift-next-gpui-kit.md)
- [工程规范](AGENTS.md)
- [决策记录规则](.agents/notes/README.md)

M1 关键窗口能力、M2 外观页、[M3 后台与存储](.agents/work/m3-results.md)、[M4 设置中心](.agents/work/m4-results.md)、[M5 智能快捷面板](.agents/work/m5-results.md)和 [M6 本地工具](.agents/work/m6-results.md)已有双屏实测。[M7 独立试用包](.agents/work/m7-results.md)已实测安装和升级。当前开发 [M8 翻译与划词](.agents/work/m8-results.md)。详见[执行记录](.agents/work/README.md)、[界面实测](.agents/work/m2-results.md)和[十二类功能对照](.agents/work/parity/README.md)。

Windows x64 使用 `cargo build --release --locked` 构建，运行 `target/release/lexift-next.exe`。程序在托盘驻留，默认按 Alt+Space 打开快捷面板，右键托盘图标可进入设置和退出。独立的 `lexift-next-probe.exe --probe` 仅供 M1 原生脚本使用。

## 工作树

新版在孤儿分支 `rewrite/gpui` 开发。旧版在原目录的 `main` 上维护，参考基线为 `v0.0.1-rc.18`（`93921ed`）。两套源码、构建目录和运行数据独立，Git 对象及分支引用共享。

使用 `git worktree list` 检查目录和分支，使用 `node .agents/scripts/verify-agent-notes.mjs` 校验决策记录。
