# 截图设置回归

PowerShell 7.4 在仓库根目录执行。只使用 target 下启用 native-tests 的本机 Release。运行时独占前台，按自有 PID、前台和测试配置身份操作，确认退出后才进入下一组。单组可追加 -Languages zh -Dpi 96。

~~~powershell
cargo test --locked -p lexift-capture-settings
cargo clippy --locked -p lexift-capture-settings --all-targets -- -D warnings
cargo build --locked --release -p lexift-next --bin lexift-next --features native-tests
pwsh -NoProfile -File scripts/capture-settings/run.ps1 -Check
pwsh -NoProfile -File scripts/capture-settings/run.ps1 -Binary target/release/lexift-next.exe
~~~

- -Check 仅校验脚本依赖和受控 TOML 解析，包含未知字段和重复字段负控。
- 每组新建私有测试配置，--capture-settings 直接进入截图页。capture-picker 只选择该配置内的 exports，或取消。该路径的身份、单链接和非重解析点均受检查。在接受目录之前采集本进程无外部遮挡的客户区图片，之后禁拍，失败记录不含用户路径或配置正文。
- 验证文件名前缀的中文、内部点、首尾空格、非法路径、设备名和 32 字符边界。按钮恢复默认仅编辑草稿。锁住当前配置时保存应失败并保持原内容，解锁后重试。滑块拖动中读取预览并验证没有写入，松手和键盘操作应分别提交。正常退出并重启，检查 12 项设置及未产生任何输出文件。

## Windows 验证

2026-12-15 本地时间。组件首轮误以为拖动自动授予键盘焦点、页签方向键自动确认。查阅 GPUI Kit 源码后改为显式 Tab 到滑块，切换页签时按 Enter 或空格。保留 target/m10/settings-tests1.log、settings-slider1.log 及 settings-tests2.log。settings-tests4.log 共 11 项通过，含 IME 组合输入和关窗后组件回收。settings-lint4.log 严格 Clippy 通过。

首次实测 target/m10/capture-settings/20261214T164235.5179464Z 中，应用返回的测试目录混用 Windows 支持的两种路径分隔符，脚本按原字符串比较失败。仅统一分隔符后重跑，路径段及目录身份仍逐项核验。

target/m10/capture-settings/20261214T164337.6018427Z 中英与 96 / 120 DPI 四组全部通过。查看初始界面、最长中文前缀、非法名称、锁定失败、选区及关闭快捷键的渲染。构建 target/m10/lexift-next-round1.exe 的 SHA256 为 0E8302F612D8AB8F893D0E74AE7DB7B4E06A9C4AA3892590A609E23E34E53060。真实系统文件夹选择器、输出路径冲突和生成图片内容由独立输出流程验收。
