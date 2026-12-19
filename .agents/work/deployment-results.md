# Windows 部署与数据清理

以[第一阶段安装记录](m7-results.md)和[安装事务决策](../notes/implemented/architecture/2026-12-14-user-install-transaction.md)为基础。2026-12-19 的专项验证只针对部署助手、数据组件和向导编译。正式安装包的默认、明确清除、升级、换目录、新旧共存、退出复验与回退尚未完成。

## W-12、W-17

- `8b53030` 的独立索引树 `21083161c035c5295b0506366bc8a2016bb0464a`，证据位于 `target/integration/purgeQA41-*.log`。格式、全目标全特性严格 Clippy、默认全目标检查、笔记校验、文档链接和对照矩阵通过。部署、存储、翻译、历史和 OCR 的 Release 测试 101 项通过，9 项忽略。其中两项已在独立进程中单独执行。其余为 OCR 的独立验收项，保留原有结果和复测要求。
- `purge01.log` 中部署、存储、翻译共 66 项通过。有正常提交、默认保留、登记失败后回滚与重试、同时改写日志、损坏封装、未来版本、外来硬链接、修改过的模型、未知文件、用户导出及模拟旧版路径。使用临时文件和内存凭证替身。强制结束进程时仍可能需要人工恢复。
- `purge-vault-win01.log` 在 Windows 当前账户下为临时目录生成两个独立随机目标，仅写入合成测试值。预检、撤销、模拟外部事务失败、原值恢复、再次提交和确认两个目标不存在均通过。未枚举目标，未访问真实账号和环境变量。真实 Windows 凭证库不是内存替身，当前账户也不能算独立 Windows 用户环境。
- `purge-nativepacks01.log` 在新的临时目录安装基础和韩文两个已固定内容的离线包。第一次模拟登记失败，重新创建资源对象后完整检查两个包均就绪。第二次确认移除已核验的 11 个文件及空目录。真实离线包，未加载已有应用数据。
- 安装程序向导清除项默认关闭，明确清除时列出偏好、记录、翻译凭证和 OCR 资源。退出码 18 表示数据校验或清理出错。对[SQLite 数据库和日志格式](https://www.sqlite.org/fileformat2.html)及[共享内存头](https://www.sqlite.org/walformat.html)采用表定义、版本、长度和标识校验。无主数据库时不清理旁路文件。历史归属检查只读取密文封装和摘要，不解密。未知目录不递归。三种语言设置的 NSIS `/WX` 语法检查在 `installer-syntax41`，用许可文件作为输入，仅检查脚本，未运行该产物。正式包需重新执行[发行审计](../../scripts/distribution/README.md)和[安装脚本](../../scripts/installation/README.md)。

## 专项复跑

精确指定测试名，不批量运行忽略用例。OCR 测试要求当前进程的 `LEXIFT_OCR_CASE` 指向本仓库 `target/m9/ocr/` 下含两个已校验离线包的 32 位十六进制测试目录名。凭证用例仅在允许写入两条随机临时合成 Windows 测试记录的环境执行。

~~~powershell
cargo test --offline --release --locked -p lexift-translation --lib -- --ignored --exact store::tests::removal::temporary_wincred_purge_uses_only_the_new_profile_and_restores_on_failure
cargo test --offline --release --locked -p lexift-deploy -- --ignored --exact profile::tests::both_ocr_packages_survive_rollback_and_retire_on_explicit_success
~~~
