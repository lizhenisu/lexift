# Lexift Next

面向 Windows 首发的跨平台桌面效率工具。采用 Rust、GPUI Kit 和 Lucide，围绕后台常驻、智能快捷面板和独立功能窗口设计。

## 开发入口

- [重构计划与 M0～M7 验收条件](.agents/notes/proposed/architecture/2026-12-14-lexift-next-gpui-kit.md)
- [工程规范](AGENTS.md)
- [决策记录规则](.agents/notes/README.md)

当前处于 M0，已建立独立工作树。首次提交和旧版归档状态以 Git 记录为准。M1 建立 Cargo Workspace 并验证 Windows 窗口、输入和渲染，关键能力通过后再开发正式页面。

## 工作树

新版在孤儿分支 `rewrite/gpui` 开发。旧版在原目录的 `main` 上维护，参考基线为 `v0.0.1-rc.18`（`93921ed`）。两套源码、构建目录和运行数据独立，Git 对象及分支引用共享。

使用 `git worktree list` 检查目录和分支，使用 `node .agents/scripts/verify-agent-notes.mjs` 校验决策记录。
