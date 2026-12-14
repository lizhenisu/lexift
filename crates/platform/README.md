# Lexift Next Windows 平台层

## 运行边界

- 原生窗口借用 GPUI 的句柄，先在隐藏状态配置角色，再定位和显示。窗口线程负责销毁。
- 主进程持有 `Instance` 到 `NativeShell::shutdown()` 完成。后台线程阻塞等待 Win32 消息，通过有界通道向应用的单一消费者发送事件。托盘和快捷键分别报告注册状态，可独立重试。
- 改键时先调用 `begin_rebind` 预留新键，保留原键。配置落盘成功后提交，失败时回滚。放弃预留对象也会触发回滚。
- `CredentialStore::system()` 在后台线程按 `ServiceKey` 读写当前用户的系统凭证。原生目标固定为 `LexiftNext.Service.v1/` 加服务键。服务键以小写英文字母开头，最长 64 字节，允许小写字母、数字以及分隔非空段的点、短横线和下划线。
- `Secret` 接收 1～2560 字节。只在调用服务时短暂借用 `expose()` 的结果，禁止将其写入日志、配置或历史。释放前清零自有缓冲区和 WinCred 返回的凭证数据。读取结果 `Ok(None)` 表示该目标不存在。权限不足、系统凭证服务不可用等错误直接返回调用方。
- 在后台读取 `Startup::current()?.enabled()`，以当前用户的实际 Run 登记为准。构造和查询不写注册表。仅当 `LexiftNext` 的 `REG_SZ` 精确匹配 `"<当前程序绝对路径>" --background` 时认作本程序的登记。设置操作在同一事务中检查和修改，遇到其他命令时返回 `AlreadyExists`。程序迁移目录时，安装器需要核对先前的确切安装路径。[Windows Run 命令长度上限](https://learn.microsoft.com/windows/win32/setupapi/run-and-runonce-registry-keys)为 260 个字符，此处按 UTF-16 代码单元计数。
- 关于页只在用户主动操作时调用 `ProjectLink::open()`。项目页、问题列表与许可文件均为固定 HTTPS 地址，不附加参数或设备信息。成功只代表系统接受了打开请求。

## 从仓库根目录复现

```powershell
cargo test -p lexift-platform --locked --release
pwsh -NoProfile -File scripts/platform/native.ps1 -Suite Credential
```

凭证用例只在随机生成的 GUID 目标上写入合成二进制值，检查失败注入、替换、读回、释放前清零、删除、空读和重复删除。系统凭证不可用的分支通过注入验证，测试不会暂停系统服务。

登录启动实测在独立的 `HKCU\Software\LexiftNext\Tests\<随机 ID>\Run` 内读写，使用另一种注册表 API 核对实际字节，验证只读权限拒绝、故障回滚和冲突保护，最后清理该 ID 的空键。真实登录启动项、注销登录和浏览器均不参与。普通测试使用回调核对固定链接、失败和再次请求。

```powershell
cargo test -p lexift-platform --locked --release --features native-tests --lib native::startup::tests:: -- --ignored --test-threads=1
```

托盘实测需独占已解锁的 Windows 11 桌面、可识别的中英文通知区域展开按钮，以及可注册的 Ctrl+F24 和 Ctrl+Alt+Shift+F23/F24。在其他桌面测试结束后单独运行。

```powershell
cargo build -p lexift-next --locked --release
pwsh -NoProfile -File scripts/platform/native.ps1 -Suite Shell
```

此组使用真实托盘图标、弹出菜单、鼠标及键盘输入，验证冲突恢复、改键事务、取消与释放。恢复测试先删除本实例的托盘项，再向自身发送 `TaskbarCreated`，不重启资源管理器。两组 Release 测试的日志分别写入 `target/platform-check/`。
