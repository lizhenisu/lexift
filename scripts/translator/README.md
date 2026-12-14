# 原生翻译与选区测试

使用已解锁的双屏 Windows 及真实中文输入法。所有手势限定当前测试进程和自建 EDIT，运行时请勿同时使用键鼠。测试副本不能换成普通 Release。

~~~powershell
cargo build --release --locked -p lexift-next --bin lexift-next --features native-tests
pwsh -NoProfile -File scripts/translator/run.ps1 -Binary target/release/lexift-next.exe -Suite All
~~~

- Manual 检查空窗、Ctrl+Enter、重复触发、主动取消、原文变化废弃旧任务、429、缺凭证、长文和固定多窗。Panel 检查面板的选区、剪贴板和过期来源路由。Source 使用新的 EDIT 进程、Alt+X、临时改绑 Alt+F8、工具条、被动显示、首次点击、拖动和缩放。
- Languages 通过无障碍名称和稳定后的真实行边界点击，分别核对源和目标的 22 次 HTTP 请求、全局配置摘要。Ime 为简中模式，在同屏原生 EDIT 和翻译输入框各送相同扫描码对照确认、取消和候选窗口位置。不修改输入法设置。其他语言单独使用时不运行简中输入法组。
- 测试进程仅对合成设置共享内存凭据。DeepL 协议端点只在 127.0.0.1 的随机端口侦听，按受控文本返回固定验证样本。只记录受控输入摘要和语言代码，不以此推断译文质量。在 native-tests 中，应用的复制动作写隔离目标摘要，不向系统剪贴板写入。设置、输出及错误保存在 target 下，不进入 Git。
- 模型组用[服务页矩阵](../service-settings/README.md)单独验证。所有实验的覆盖与缺口见[M8 记录](../../.agents/work/m8-results.md)。
