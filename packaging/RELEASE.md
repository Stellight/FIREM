# FIREM v1.0 上线检查单

**RC14 当前暂缓正式发布。** 候选版只用于测试。RC 的一次性更新密钥不具备跨构建信任，不能通过改名、替换签名或直接复制到正式目录来升级为正式包。

[Code signing policy](../CODE_SIGNING.md) · [更新密钥保管与离线备份](UPDATE-KEY.md)

下列本地发布者证书流程与拟接入的 SignPath 流程独立。正式更新密钥已另外生成，不能代替 Windows 代码签名。

## 放行前

- 保留已测候选版、源码版本和测试日志。以实际使用的四个文件的 SHA-256 标识一次构建。同版本重打包会改变测试密钥，原验收记录只对应原文件。
- 在 Windows 10 和 Windows 11 x64 的隔离交互会话中，验证安装、快捷方式、便携模式、升级、依赖变更、恢复、托盘退出和后台进程退出。当前已完成 Windows 11 本机验收，Windows 10 待验。
- 在两块不同缩放的扩展屏上运行 `desktop/tests/visual.ps1 -RequireMixedDpi -RequireHotPlug`。若外接屏为 Windows 主屏，追加 `-DisconnectPrimary`。按提示断开显示测试窗口的屏幕，再在窗口隐藏后重连。RC14 已实测断开 125% 主屏、回迁到 150% 屏幕并重连通过。保留显示器数量、各屏 DPI 与窗口位置的结果。单屏跳过和模拟事件不计入真实接驳通过。
- 在预先部署的 LocalService 隔离机中，运行 `python -B crates/service/tests/service_observe.py <工作区> <数据目录>`。核对服务账户、进程、文件监听和心跳。另在隔离机验证授权撤销后启动失败及权限恢复后重新启动。禁止在真实用户工作区做故障注入。
- 候选版回归命令见 [README](../README.md)。进程树工作集达到 200,000,000 字节即停止放行。需要更长的观察时可执行 `desktop/acceptance.ps1 -SoakMinutes 60`，两种模式各至少一小时，使用独立的 Windows 交互会话。保存每轮记录，检查工作集、私有字节和句柄是否持续上升。

## 签名和独立验包

1. 补齐外部验收并确认正式版本号。同步 VERSION、crates/service/Cargo.toml 和 Cargo.lock，检查差异并重跑锁定依赖的构建与测试。正式打包不能使用 --test-key。
2. 仅在可信签名机配置 README 所列更新密钥、Windows 发布者证书、SignTool 和 HTTPS 时间戳服务。执行 `node packaging/package.mjs --preflight`。退出 2 表示缺项。预检不证明时间戳服务器在线，也不能代替实际签名。
3. 预检通过后运行 `node packaging/package.mjs`。签名流程会在本地生成 target/distribution/signed 下的版本目录，不自动上传。已经存在的正式目录禁止覆盖。
4. 在独立验包环境使用相同版本的受信任源码与四个正式产物。只配置可信渠道取得的 FIREM_UPDATE_PUBLIC_KEY 和 FIREM_CERT_THUMBPRINT，准备受信任的 Windows SDK SignTool。不要从待验包中选择信任根。执行 `node packaging/check-release.mjs`，保存输出到产物目录之外。退出码必须为 0，且 verified 必须为 true。检查先验两份更新签名，再核对 Windows 发布者与时间戳，使用安装器的 --extract 模式在临时目录比对两套程序，并调用已核验的随包服务复验。无需私钥。
5. 对实际签名后的两个发行载体再做隔离启动和恢复验证，记录操作系统、版本、摘要及结果。检查公开目录仅含安装器、便携 ZIP 和各自同名追加 .sig 的两个签名文件。代码签名、更新签名、兼容性与恢复有任一项失败时暂停发布。上线操作需要单独授权。

## 撤回与回滚

1. 停止分发有问题的版本，记录版本和 SHA-256。保留故障包、日志和故障数据副本。先退出托盘并确认工作进程与系统服务已停止。
2. 升级前应在停止写入后备份整个应用数据目录，包括 firem.sqlite、snapshots.sqlite、任何 WAL 文件与设置。便携版位于程序目录下的 FIREM-Data，安装版位于当前用户 LocalAppData 下的 dev.firem.desktop。保存源码和环境的独立备份，限制备份访问。
3. 对旧版本使用升级前备份的一份新副本。不要让旧程序直接打开升级后的数据库，也不要只替换其中一份数据库。若没有升级前的可用备份，先停止回退，保留现场。
4. 核对项目 UUID、收藏、标签、索引及快照。应用数据回退不会自动撤销项目环境的变化。需要恢复环境时先预览差异并单独审批，确认源码清单未变，再恢复后台任务。回退期间新增或修改的数据应另行核对。
5. 可执行 `python -B -X utf8 crates/service/tests/rollback_smoke.py --previous <可信旧版便携包>` 演练。该命令在临时目录中使用当前本地候选安装器和指定旧包，不接触用户数据。
