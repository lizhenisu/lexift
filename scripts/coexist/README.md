# Windows 双版本共存回归

本套件把旧版 v0.0.1-rc.18 的 Slint 窗口、Win32 托盘、实例协调与标注快捷键保留在一个独立测试副本里，同桌面运行启用了 native-tests 的 Lexift Next。两边均使用临时数据。桌面检查只适合独占、解锁的 64 位 Windows 测试会话。

## 复测

在 rewrite/gpui 根目录运行。需要 PowerShell 7.4+、Python 3.12+、Git、锁定的 Rust 1.98.1 MSVC 工具链、Windows SDK，以及已缓存的旧锁文件依赖。离线构建不下载缺失包，也不会修改全局 Cargo 源缓存。先单独生成 Next 的 native-tests Release 可执行文件，再运行下面的命令。最后一条命令会操作真实桌面，需要独占时段。

~~~powershell
python -I -B scripts/coexist/build.py
pwsh -NoProfile -File scripts/coexist/check.ps1 -Binary target/m7/lexift-next-native.exe
pwsh -NoProfile -File scripts/coexist/run.ps1 -Binary target/m7/lexift-next-native.exe
~~~

单独排查某一方向时可传 -Orders old-first 或 -Orders next-first。只检查脚本语法、类型和路径守卫时使用 check.ps1 -SourcesOnly。每轮运行前检查 Alt+A、Alt+Space 和 Ctrl+F9 是否可用，若有其他程序持有这些键，停止测试并保留失败记录。请勿为了测试关闭其他应用或篡改系统设置。

## 隔离措施

- archive.py 读取固定 Git 对象 93921edddc2544df453bd962f0b83ef42eb09f45，核对标签与工作树分支，再导出限定目录。该过程不切换分支、不复制旧工作树的未跟踪文件、不改 Next 工作区依赖。
- 导出、编译、Cargo 主目录和证据放在 target/m7/legacy。只读取与 Cargo.lock 匹配的本地 crate 包及索引，逐包验证 SHA256。临时 Cargo.lock 仅为锁定的工具包提供本地路径。Slint 后端只创建 SilentClipboardContext。构建使用 --locked --offline -j 4。
- patch.py 对导出内容做唯一标记替换，标记不符即终止。编译时要求 m1-demo，使用旧版固定翻译服务与内存凭证。移除日志初始化、用户设置入口、登录启动、链接和在线查询、选区监听、剪贴板、历史、OCR 和模型初始化、屏幕截取和录制服务。旧版保留窗口几何和绘制、原始托盘、实例及 Alt+A 注册实现。其他快捷键不注册。
- 旧版实例互斥体、协调类名和通知均附加独立后缀，二启只允许向测试主进程 PID 发通知。旧版可执行文件必须在生成目录下的专用 runs 子目录启动，并同时通过固定文件名、唯一参数、32 位会话 ID 和本地许可文件校验。检查路径是否含重解析点，使用临时 config.toml。子进程环境不继承密钥、代理和真实用户目录变量。
- build.py 在加载前检查 x64 桌面 PE 的直接导入，要求 RegisterHotKey、UnregisterHotKey 与 Shell_NotifyIconW，并拒绝剪贴板、凭证、注册表写入及 WinHTTP 请求等入口。verified.json 绑定源码补丁、工具输入与文件摘要。每次启动前重新校验可执行文件身份与 SHA256。
- Next 必须带本工作树 native-tests 特征和配置路径。按该构建原生约定，在 target/m3/profiles/pair-<32 位随机 ID> 使用独立配置、空来源和成功命令历史。禁止启用真实剪贴板入口。此流程不会触发登录启动写入。
- 输入前核对测试进程、窗口和前台身份。两版托盘图标 ID 相同，分别用自己的 HWND、PID、Shell_NotifyIconGetRect、Explorer 按钮名称与边界交叉确认。必要时只调用系统的“显示隐藏的图标”。脚本仅保存加中性底板、无遮挡的测试客户区，禁止保存桌面、通知区域、标注画布和第三方窗口。异常时按自己的 Process 对象收尾，绝不按名称批量终止程序。

## 断言与证据

1. 旧版先启动时由旧版占用 Alt+A。验证 Next 真实冲突提示、通过设置录制 Ctrl+F9、指南中的生效键及重启后的按键与配置。Next 退出后旧版仍能显示、关闭标注工具栏。
2. Next 先启动时验证 Alt+Space 与旧 Alt+A 独立响应。旧版退出后，Next 改用 Alt+A，旧版再次启动时应检测冲突，托盘和设置仍能使用。Next 退出并重启旧版后再次验证 Alt+A。
3. 两个方向均检查两个托盘宿主、左击入口、右键菜单、设置、取消与退出、二次启动的焦点及独立性。检查设置和历史数据库在另一版操作前后的 SHA256，退出后解析两套 TOML，并以只读模式验证 SQLite 完整性、表结构、成功命令及时间戳。
4. 在 target/m7/legacy/evidence/<UTC 运行编号> 查看 session.json、events.jsonl、截图，以及 result.json 或 failure.json。保留首次失败，复测使用全新编号。自动化状态和截图人工复核分开登记。

[图片导入和复制对照](images.md)另用同一提交的受控图像适配器，分别核对旧版与 Next 的实际输出。

## 证据边界

这是隔离源码副本间的原生桌面验证。禁用的服务、正式包的生产互斥体和用户存储、旧版安装与卸载、跨版本安装程序的相互影响、证书与系统策略仍须单列。导入表检查不能证明所有间接系统调用。Windows Shell 可能保留测试通知图标的系统元数据，本套件不改注册表清除它。正式包的双装、升级和卸载应在经授权、可恢复快照且关闭剪贴板重定向的独立 Windows 虚拟机中验证。
