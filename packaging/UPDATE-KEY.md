# FIREM 更新密钥保管

## 公开部分

- 项目公钥保存在 [update-public-key.hex](update-public-key.hex)，内容为 32 字节 Ed25519 原始公钥的十六进制编码。核对时使用独立保存的可信副本。公钥可以随源码公开。
- Windows Authenticode 由独立的发布者密钥生成。SignPath 申请、GitHub Actions 预构建都不需要更新私钥。不要将其发给基金会、填入网页、写入 GitHub Secrets、日志或聊天。
- RC14 已发出的本地测试产物仍使用一次性更新密钥。未签名审阅构建嵌入项目公钥，并不表示该包已获得发布批准。

## 本机操作

仅在可信来源的干净脚本目录中运行。Windows 当前账户下的其他进程也可能访问该账户可解密的数据。不要在不受信任的 PR、共享构建机或受污染的 Node 环境中操作正式密钥。

私钥文件位于当前用户本地应用数据目录下的 FIREM\Signing\update-ed25519-v1.dpapi。它通过 Windows DPAPI CurrentUser 保护，目录 ACL 限于当前用户。任何已有的发布身份都应继续使用同一把密钥。不得删除旧文件或修改公钥来绕过检查。

~~~powershell
pwsh -NoProfile -File packaging/local-key.ps1 -Action Check
pwsh -NoProfile -File packaging/local-key.ps1 -Action Preflight
~~~

Check 核验权限、解密、签名和公钥匹配。Preflight 还检查本地 Authenticode 配置，缺少发布者证书或时间戳地址时退出 2。环境变量仅在子进程运行期间设置。参阅[签名政策](../CODE_SIGNING.md)，云签流程尚未接通。

## 首次正式发布前备份

**不要只复制 .dpapi 文件。** 新电脑或重装后的账户可能无法打开。先在密码管理器生成并保存至少 24 个随机字符的独立口令。将示例盘符替换为本人控制的离线加密介质，在本机交互终端执行，按提示输入两次口令。不要将口令写在命令行上。

~~~powershell
pwsh -NoProfile -File packaging/local-key.ps1 -Action Backup -BackupFile "E:\FIREM-update-v1.pem"
~~~

备份以加密 PKCS#8 写入新文件，导出前验证公钥和内存中的解密结果。写完后将介质离线保管，口令与备份分开保存。仅在新的可信账户上恢复到空密钥位置，提前独立核对项目公钥。恢复不会覆盖已有私钥。

~~~powershell
pwsh -NoProfile -File packaging/local-key.ps1 -Action Restore -BackupFile "E:\FIREM-update-v1.pem"
pwsh -NoProfile -File packaging/local-key.ps1 -Action Check
~~~

如密钥丢失或疑似泄露，应暂停发布。现有客户端固定信任构建时的公钥，需要单独设计经过验证的信任迁移或重新安装流程。
