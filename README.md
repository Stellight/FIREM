# FIREM 开发环境管理器

FIREM 全称为 Firefly Runtime Environment Manager。Firefly 取意于《崩坏：星穹铁道》中的流萤，桌面配色参考了她的[衣饰](https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/image/character_portrait/1310.png)与[虹膜](https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/image/character_preview/1310.png)。

FIREM 是面向 Windows 的本地开发环境管理器。它可以发现项目、识别 Python 和 Node.js 环境、对比依赖版本，并在执行变更前提供预览、审批与恢复点。工作台采用 WPF 和 Rust，支持环境快照、空间管理、后台自动化、可选 AI 辅助及只读 MCP 接入。参阅[产品规格](docs/01-product/PRD.md)和[桌面架构](docs/adr/0002-native-only.md)。

FIREM 免费开源，采用 [Apache-2.0](LICENSE)。维护者为 [@Stellight](https://github.com/Stellight)。

[Code signing policy](CODE_SIGNING.md) · [Privacy policy](PRIVACY.md) · [安装与卸载](#installation-and-removal) · [更新公钥](packaging/update-public-key.hex)

[未签名构建工作流](.github/workflows/signpath-preview.yml) · [更新密钥保管](packaging/UPDATE-KEY.md)

## Installation and removal

安装版按当前用户安装至 %LOCALAPPDATA%\Programs\FIREM 下的版本目录，并创建开始菜单快捷方式。便携版解压到工作区之外可写的目录，保留 portable.flag。

卸载前先从托盘退出并停止已配置的后台任务。若单独注册了 Windows 服务，应由部署管理员先停止并移除该服务。安装版仅移除对应版本的程序目录和开始菜单快捷方式。便携版先备份其中的 FIREM-Data，再移除该版本目录。安装版数据保留在 %LOCALAPPDATA%\dev.firem.desktop。多个版本可能共用数据，清除数据前请确认已备份索引、快照及配置。卸载无需删除项目源码或开发环境。

## v1.0 发布前验收

正式上线、独立验包和回滚流程见[上线检查单](packaging/RELEASE.md)。RC14 使用测试更新密钥，尚未正式放行。

当前版本为 1.0.0-rc.14，已进入发布冻结期。安装目录与快捷方式包含候选版本号。不同安装版本默认共享用户数据，验收请使用隔离目录。

使用 PowerShell 7.4 或更高版本，在 Windows x64 交互会话中运行。先完成下文的开发构建。候选版仅在显式指定 --test-key 时使用一次性测试密钥。测试包重新打包会替换同版本测试产物和签名。正式版始终需要发布密钥。

~~~powershell
cargo test --locked --workspace
node --experimental-strip-types --test desktop/library.test.mjs
node packaging/signing-check.mjs
node packaging/package.mjs --test-key
.\desktop\tests\browser.ps1 -Portable
python -B -X utf8 -u crates/service/tests/ai_smoke.py
python -B -X utf8 -u crates/service/tests/mcp_smoke.py --extension
python -B -X utf8 -u crates/service/tests/recovery_smoke.py
python -B -X utf8 -u crates/service/tests/rollback_smoke.py --previous target/distribution/FIREM-1.0.0-rc.13-portable.zip
$previous = foreach ($rc in 13..1) {
    '--previous'
    "target/distribution/FIREM-1.0.0-rc.$rc-portable.zip"
}
python -B -X utf8 -u crates/service/tests/compatibility.py @previous --previous target/distribution/FIREM-0.9.0-dev-portable.zip
.\desktop\tests\visual.ps1
python -B -X utf8 -u crates/service/tests/query_smoke.py
python -B -X utf8 -u crates/service/tests/automation_smoke.py
python -B -X utf8 -u crates/service/tests/snapshot_smoke.py
python -X utf8 -u crates/service/tests/release_smoke.py
.\desktop\smoke.ps1 -Portable
.\desktop\native-smoke.ps1
.\desktop\native-smoke.ps1 -NativeOnly
.\desktop\acceptance.ps1

~~~

- --previous 会执行指定旧包内的服务，每个版本使用独立的临时工作区。可重复传参或只保留手头的版本，只能提供可信本地构建。省略参数会明确跳过跨版本数据验证。测试安装仅在临时目录创建程序文件和快捷方式。
- 在混合缩放实机上运行 .\desktop\tests\visual.ps1 -RequireMixedDpi，要求窗口在至少两种实际 DPI 下通过工作区与缩放核对。普通模式单独报告跳过的硬件条件。实际拔插验收追加 -RequireHotPlug。起始为两块扩展屏，默认断开 Windows 副屏。外接屏若设为主屏，另加 -DisconnectPrimary。根据提示断开显示测试窗口的屏幕，等窗口回迁并隐藏后再接回。每步限时 120 秒。程序不会修改系统显示设置。
- 持续交互使用 .\desktop\acceptance.ps1 -SoakMinutes 5。参数为每种模式的最低分钟数，按需与托盘各运行一次。每轮 4 次搜索或清空和 10 次页面交互，记录进程树工作集峰值、样本数、桌面私有字节和句柄数。长测可将分钟数设为 60 或更长。
- acceptance.ps1 使用临时工作区验证访问权限不足时的扫描、千项目首屏和搜索、进程内存、托盘恢复与退出。运行时会短暂显示测试窗口和菜单。测试依赖 WinForms NotifyIcon 或旧版 tray-icon 的回调，更新依赖后需复核。原生界面的活跃进程树工作集采样达到 200,000,000 字节时测试失败。

### RC14 WPF 原生 Windows 桌面

白色工作区使用深青色主按钮与浅青色选中背景，技术栈同时显示色点和文字。暂用青色折翼 F 标志，收藏使用黄色星标。WPF 控件统一圆角，悬停、滚轮、切页和详情标题区过渡遵循 Windows 动画设置。跨屏移动和托盘恢复时按当前显示器的可用区域调整窗口，临时缩小后在空间允许时恢复本次会话中的正常尺寸。详情显示项目路径，悬停查看项目 ID。见[视觉规范](docs/02-design/visual-direction.md)。

- 项目详情的「权限与服务」展示项目的 AI 使用情况、MCP 授权与审计、工作区后台状态和迁移条件。可拒绝待发送请求、撤销单个项目的客户端授权、检查本地备份结构和验证更新包。在「项目概览」打开「AI 辅助」可配置模型、本地诊断、核对外发内容和预览离线修复。源码需要单独授权。参见[权限、维护与后台状态协议](docs/07-protocol/access.md)。
- 项目详情的「操作记录」可按快照恢复、资源管理和自动化任务筛选，每页 20 条。选中待审批计划会重新核对内容，可以拒绝或经二次确认执行。排队任务可取消。在「项目概览」打开「快照与方案」可保存、对比和预览恢复。意外退出后若计划仍显示执行中，选择「核对中断状态」，按提示检查保护快照和目录现场。见[操作记录与计划复核协议](docs/07-protocol/activity.md)。
- [桌面架构决策](docs/adr/0001-desktop.md) 记录 WPF 的视图、页面状态和 Rust 服务适配器边界。依赖浏览已接入[分页查询接口](docs/07-protocol/queries.md)。打开项目先读环境概览，进入依赖页按需查询依赖和诊断，每页 60 项。按包反查和组合搜索目前通过 CLI 或 JSON-RPC 使用。桌面卡片仍在本地过滤。
- 默认入口 firem-desktop.exe 使用 .NET Framework WPF，直接调用同目录的 Rust 服务。构建、安装和运行均无需 WebView2。Ctrl+K 聚焦搜索，按名称、相对路径、技术栈、清单或标签过滤。项目每页 60 项，首批绘制 12 张卡片，靠近底部继续加载，也可以手动展开本页。单击卡片或按 Enter 打开详情抽屉，Esc 关闭。支持收藏、标签、VS Code、确认移除及重新识别环境。
- 在「项目概览」核对组件路径和识别依据，可按组件打开 VS Code。「重新识别环境」刷新静态检查和依赖索引。「环境与依赖」可切换 Python 或 Node.js 环境，搜索包名，按差异、声明、已安装或未验证过滤，选中依赖查看来源和引入路径。
- 在可写环境点「新建变更」，每行一项，最多 20 项。用 `sample==2.0` 指定精确版本，用 `-sample` 卸载。默认只使用数据目录内的 wheels 和 npm-cache。联网需要单独勾选。「生成预览」保存计划，不改变安装目录。在「安全变更」检查目标、差异、阻断项和警告，再决定拒绝或批准。服务会复核基线、在临时副本上操作并验证结果。需要撤销时从历史记录选择已验证计划，点「恢复到变更前」并再次确认。外部修改可能阻止执行或恢复。
- 界面默认使用 WPF 软件渲染以减少常驻资源。若高分辨率下滚动不流畅，可用 firem-desktop.exe --auto-render 让 WPF 自行选择渲染方式。
- 从侧栏「发现项目」可选择 Everything 和实例名，扫描后核对证据、调整所属项目并勾选导入。全选仅作用于当前筛选结果，隐藏的选择会保留。侧栏还可直接进入「资源中心」「MCP 接入」「后台与自动化」「迁移与更新」。
- [RC10 桌面架构](docs/adr/0002-native-only.md) 统一采用 WPF。运行 `.\desktop\acceptance.ps1 -Rounds 5 -ActiveOnly` 可连续执行 360 次搜索和清空。另可运行 `.\desktop\native-smoke.ps1 -NativeOnly -NpmCache .tools/v03-npm-cache`，需要本地 Python、pip 和带 npm 的 Node.js，以及包含 picocolors 1.1.0 的专用离线缓存。它会复制缓存、构造临时 wheel，经界面审批安装并恢复两种环境，同时检查进程树工作集。

### 项目库与运行时

- 桌面启动读取 v1.library 摘要。详情按项目标识调用 v1.members，扫描预览用 v1.groups 还原分组。v1.list 和 CLI 保持原有格式。三项新查询仅用于本地所有者接口。

### 工作区发现与 Everything

- 默认使用原生扫描。打开侧栏「发现项目」，勾选「使用 Everything 加速」，再点「扫描工作区」。默认实例留空，命名实例填启动时使用的实例名。已在项目库中的用户也可从扫描预览切换并重新扫描。
- Windows 上查询当前会话的 Everything 桌面实例。仅有后台索引服务时可能无法连接。FIREM 不启动或安装 Everything。没有安装、实例无响应、非本地盘、结果过多、格式异常或无有效候选时自动回退，预览显示实际来源。若索引只包含部分目录或更新滞后，请关闭加速再扫描。
- 查询仅提交当前本地工作区路径及清单、脚本匹配条件。依据 [Everything SDK 的 IPC 接口](https://www.voidtools.com/support/everything/sdk/) 返回的候选目录缩小原生遍历范围。扫描从授权根目录出发，过滤链接、虚拟环境和生成目录。导入时仍由原生扫描重新核实。v1.scan 可传入 everything 布尔值和可选 instance 字符串，响应新增 source 和 fallback。

- 在有可信 Everything 1.4 的机器上，执行下列测试会创建单独的临时命名实例和样例目录。请将示例路径替换为本地程序路径。对照内存测试需要保留 RC1 便携包。

~~~powershell
python -B -X utf8 -u crates/service/tests/everything_smoke.py "C:\Program Files\Everything\Everything.exe" --scale --service target/release/firem-service.exe
.\desktop\acceptance.ps1 -Baseline
~~~

## Windows 桌面工作台

在项目根目录使用 PowerShell 7、Rust 1.88 GNU、MinGW-w64 和 .NET Framework 4.8 编译器。构建脚本优先使用本机项目内的 Rust 工具链，也可使用 PATH 中的 Cargo。运行打包脚本还需要 Node.js。

```powershell
.\build-desktop.ps1
.\target\debug\firem-desktop.exe
```

- 从左上角选择工作区，点击「扫描工作区」。在预览里检查文件名、技术栈和所属项目，勾选组件后点击「导入所选」。筛选时，隐藏的勾选项仍计入导入总数。
- 项目库按项目 UUID 分组。按 Ctrl+K 搜索名称、相对路径、技术栈或清单名，点击卡片查看缓存检查时间和证据。新组件需确认导入。已导入组件可通过后台规则重新识别，依赖索引可单独刷新。
- 桌面端将工作区路径和索引保存在应用本地数据目录（通常为 %LOCALAPPDATA%\dev.firem.desktop），与手动运行服务时自行指定的目录相互独立。重启时读取上次工作区的索引。
- 独立启动时关闭主窗口后驻留托盘。左键托盘图标恢复窗口，右键菜单可以退出。请保留同目录的 firem-desktop.exe 和 firem-service.exe。
- 修改前端后请从托盘退出再重新构建。XAML 与图标直接嵌入原生桌面。构建脚本加 -Release 可编译优化版。

### v0.9 迁移与更新

在左上角选择工作区，再打开侧栏「迁移与更新」。

1. 唤醒休眠项目，导出到新的 JSON 文件。每份备份对应一个工作区，最大 16 MiB。包含项目 UUID、相对目录、组件分组、标签、收藏和已有自动化规则。文件为明文，标签或规则名称可能含私人信息，请妥善保管。
2. 单独复制项目文件，选择一个尚未导入项目的目标工作区，点击「预览迁移」。新根目录自动替换旧根目录。项目改名时修改目标项目的相对路径，组件跟随移动。用 / 分隔目录，根目录填点号。预览会重新扫描本机组件，缺失、重复和越界会阻止恢复。
3. 换机默认保留 UUID。如果本机仍有同标识项目，请选择「创建副本」。可以选择导入规则，导入后按需运行且规则全部停用，已有规则不会被覆盖。修改后重新预览并确认恢复。恢复会重新核对预览，一次性写入全部项目。
4. 在项目库重新探测环境。备份不包含项目文件、环境、快照、模型配置和凭据、MCP 授权、历史或缓存。升级时自动生成的 firem-vN-*.sqlite 是本机完整索引副本，可能含敏感配置，请勿作为换机文件分享。

桌面与本地服务通过 v1.maintenance 调用 export、preview、apply 或 verify，操作名放在 op，文件位置放在 path。mapping 按原 UUID 指定目标项目目录，copy 和 rules 为可选布尔值。apply 还需提交原选项、预览 token 和 confirm=true。MCP 不开放这些操作。

#### Windows x64 打包与验证

需要 PowerShell 7、.NET Framework 4.x 的 64 位 C# 编译器和上述构建环境。

~~~powershell
node packaging/package.mjs --test-key
python -X utf8 -u crates/service/tests/release_smoke.py
.\desktop\smoke.ps1 -Portable
~~~

- 产物位于 target/distribution。安装版按用户安装到 %LOCALAPPDATA%\Programs\FIREM 下的版本目录并创建开始菜单快捷方式。拒绝覆盖已有目录。退出应用后可手动移除相应程序目录和快捷方式，索引独立保存。
- 便携版请解压到工作区之外可写的目录。保留 portable.flag，启动 firem-desktop.exe。索引保存在旁边的 FIREM-Data 中。不要将运行后的整个目录作为干净安装包分发。
- 手动检查更新时，将包和同名追加 .sig 的文件放在一起，选择 EXE 或 ZIP。服务使用构建时固定的 Ed25519 公钥验证签名，再核对平台、文件名、大小和 SHA-256，比较语义版本。不会联网下载或自动运行安装包。
- 测试包使用一次性密钥，仅能核验同一批构建，维护页面标明测试密钥。直接构建且未配置公钥时会拒绝验证。
- 在可信签名机运行 node packaging/package.mjs --preflight。只检查更新密钥对、同版发布目录、证书与私钥状态、时间戳地址格式和 SignTool。输出不包含密钥、证书指纹或路径。缺项退出码为 2。此命令不构建、不签名、不请求时间戳。发布前仍需实际验证签名链与时间戳。
- 正式打包在可信构建环境执行 node packaging/package.mjs。FIREM_SIGNING_KEY 指向仓库外受保护的 Ed25519 私钥（当前用户 DPAPI 文件，或受控的 PEM 文件），FIREM_UPDATE_PUBLIC_KEY 为对应的 64 位十六进制公钥。公钥必须匹配 packaging/update-public-key.hex。跨版本沿用相同更新密钥。不要提交私钥。
- Windows 发布者签名另需 FIREM_CERT_THUMBPRINT（40 位证书指纹）、FIREM_CERT_STORE（默认 CurrentUser，可选 LocalMachine）、FIREM_TIMESTAMP_URL（HTTPS RFC 3161 服务）以及 Windows SDK [SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)（优先 FIREM_SIGNTOOL 绝对路径，然后 PATH，也支持项目内 .tools/sdk-10.0.26100.9457-x64/signtool.exe，后者校验固定 SHA-256）。正式流程签署并核验原生桌面、Rust 服务和安装器的发布者及时间戳，再生成更新签名。发布前使用本次构建的 Rust 服务校验磁盘上的两个包、签名模式和版本，在临时目录解包对比安装器与便携包的程序文件，并复核正式发布者。通过后一次性发布到 target/distribution/signed/版本号，不覆盖既有版本。

### 项目管理

点击项目卡片进入详情。收藏项目排在前面，可结合「仅看收藏」、标签和搜索筛选。标签以中英文逗号分隔，保存时去除首尾空白和重复项。每个项目最多 20 个标签，每个标签最多 32 个字符。

「用 VS Code 打开」启动项目目录。组件目录与项目目录不同时，可以单独「打开组件」。Windows 下查找用户或系统默认安装位置，以及 PATH 中带 code.cmd 的 VS Code bin 目录，直接调用 Code.exe。

项目详情自动做一次静态检查，可点击「重新检查」。依据已导入的生态，在组件目录查找下列信息。

| 生态 | 检查内容 |
|---|---|
| Python | pyproject.toml 的 requires-python、.python-version、.venv 或 venv 的 pyvenv.cfg、常见锁文件 |
| JS/TS | package.json 的 engines.node 和 packageManager、Node 版本文件、锁文件、node_modules |
| C/C++ | CMake 最低版本声明、预设、vcpkg 清单及构建缓存 |
| .NET | global.json 的 SDK 版本、NuGet 锁文件和资产文件 |
| Docker | Dockerfile 首个 FROM 声明、常见 Compose 文件 |

### v0.8 后台与自动化

选择工作区并导入项目，打开侧栏「后台与自动化」。工作区之间的运行模式、规则、计划和任务相互独立。新工作区默认按需运行。选择「托盘后台」并保存后，点「重新读取」确认监听已启用，再修改已导入组件的清单或锁文件。在任务记录中查看处理结果，或从项目详情和 MCP 查看最新缓存。

| 模式 | 生命周期 |
|---|---|
| 按需 | 不常驻工作进程。用「重建索引」或「立即执行」运行已启用的规则 |
| 托盘后台 | 桌面端负责启动和看护工作进程，关闭窗口后继续运行。退出应用、切换工作区或切回按需模式会通知原进程结束 |
| 系统服务 | 由 Windows 服务控制管理器独立托管。桌面端只保存模式，不安装服务或提升权限。尚未部署或启动时会显示等待连接 |

**规则与任务**

- 可新增、修改、启停、删除规则，每个工作区最多 40 条。可选全部项目、仅收藏或指定项目。触发方式包括后台启动、文件变化及每 1 至 43200 分钟执行。动作限于更新索引、检查依赖、空间盘点与缓存提醒、闲置休眠提醒。盘点覆盖整个工作区，提醒类动作仅限启动或定时触发。
- 预设规则包括启动核对、文件变化更新、每日依赖诊断、每周空间盘点和每天评估闲置项目。缓存阈值默认 10240 MiB，闲置阈值默认 60 天。闲置时间按观察到的文件事件、通过 FIREM 打开 VS Code 的时间估计，缺失时使用组件检查时间。提醒显示在任务记录中。诊断使用本机元数据，不查询远程包源。
- 监听清单、锁文件、Python 和 JS/TS 脚本、虚拟环境标识、已安装包元数据与目录变动。防抖间隔默认 600 毫秒，范围 200 至 10000 毫秒。合并同一规则和组件的重复排队任务。忽略版本库、构建产物、缓存和 FIREM 内部恢复目录，不读取普通脚本正文。监听批次溢出会重新核对，监听建立失败时提示并每分钟重试。未覆盖的外部变化可由定时检查或手动重建补查。
- 更新范围为已导入的组件。单组件重新识别技术栈，按清单与锁文件前 8 MiB、运行时和依赖检测结果计算指纹。发生变化才替换对应环境和依赖记录，手动「重建索引」强制更新。未找到清单或脚本时保留管理关系，目录不可读时报告失败。休眠项目跳过环境更新。新增的项目或组件仍需通过发现页确认导入。只对已开启自动快照的环境按差异保存快照。
- 工作进程按数据目录和工作区互斥，逐个处理组件。定时任务持久化，到期时按当前时间计算下次检查，停机期间错过的周期合并补跑。更改模式或修改对应规则会取消尚未执行的旧任务。可取消排队任务，已开始的单组件检查或盘点会执行至安全结束。意外退出后，下一次启动会将原运行中任务标为中断，可选择重试。后台清理超过 90 天的已结束记录，面板最多显示 100 条，排队及运行中的任务优先。
- 自动化不执行项目脚本，不调用模型，不自动安装依赖、清理、休眠或恢复。MCP 仍只读缓存。v1.dependencies 的 componentTimes 按组件给出缓存检查时间，checkedAt 为最近检查时间。

**服务入口**

桌面使用 firem-service.exe 工作区 数据目录 worker，以标准输入管道存活作为托盘进程的生命周期信号。独立 Windows 服务入口为 firem-service.exe 工作区 数据目录 service，服务名 FIREM，使用独立进程。部署时使用完整绝对路径，分别引用可执行文件和两个目录。服务账户须为非提升的受限账户，能读取工作区并读写专用数据目录。请先用桌面端完成数据库迁移并选择系统服务模式，再由管理员部署与启动。切走该模式会结束原工作进程，切回时需重新启动系统服务。本开发版未附带服务安装器。

在隔离测试机运行 firem-service.exe 工作区 数据目录 service-check。它以当前身份检查工作区枚举、既有索引写事务、互斥锁与服务模式，可能创建锁文件，不启动任务。environmentIssue 为空表示环境检查通过。交互会话仍会因没有服务登录身份返回退出码 2。真实服务入口还拒绝提升令牌、管理员、LocalSystem 和 NetworkService。

在干净虚拟机上使用 [LocalService](https://learn.microsoft.com/en-us/windows/win32/services/localservice-account) 部署独立 FIREM 服务，程序目录只读可执行，工作区可读，仅为专用数据目录授予修改权限。启用文件变化规则并启动服务后执行 python crates/service/tests/service_observe.py 工作区 数据目录，检查运行账户 SID、进程稳定性、监听与心跳更新。观察脚本不注册或启停服务。另需验证撤销目录权限后启动失败、恢复权限后重启成功。

管理接口 v1.automation 支持 list、save、run、cancel 和 retry。save 传当前 revision 及完整 settings，防止旧配置覆盖新版本。run 传 revision、ruleId，cancel 传 jobId，retry 同时传 revision、ruleId 和 jobId。MCP 不开放该接口。

### v0.7 MCP 与外部工具

在桌面端打开工作区，导入项目并在项目详情中完成环境检查。点击侧栏「MCP 接入」，填写便于识别的客户端名称，选择一个或多个项目并填写有效天数，按需开启依赖权限。核对授权后签发令牌。令牌仅在签发时显示一次，遗失后请撤销并重新签发。每个客户端建议使用单独令牌。

- **VS Code 内置 MCP**　将面板中的 command 和 args 填入用户级 mcp.json 的 servers.firem，配置 env.FIREM_MCP_TOKEN 为 `${input:firemToken}`，在 inputs 声明 id 为 firemToken、type 为 promptString、password 为 true 的输入项。启动时输入令牌。参见 [VS Code MCP 输入变量](https://code.visualstudio.com/docs/agents/reference/mcp-configuration)，不内嵌明文令牌。其他支持 stdio 的客户端可参考通用配置，使用客户端的凭据存储为子进程设置 FIREM_MCP_TOKEN。请勿提交本机绝对路径和凭据。
- **VS Code 扩展**　可从 VSIX 安装 target/firem-readonly-0.7.0.vsix，使用命令面板「FIREM 连接桌面工作区」，选择可信的 firem-service.exe，确认工作区后输入令牌。随后可运行「FIREM 查询项目与环境」与「FIREM 诊断依赖」。扩展使用桌面端默认数据目录和连接时的工作区，切换工作区后请重新连接。详见 [扩展说明](vscode/README.md)。
- **权限边界**　MCP 默认无授权。每次调用重查工作区、授权令牌摘要、有效期、项目 UUID 和工具范围。撤销后下一次调用生效。移除再导入同一路径不会继承授权。客户端名称为签发时填写的标签，令牌持有者享有对应权限。此边界适用于 mcp 和 mcp-call 入口，无法限制拥有本机用户文件权限的进程直接访问数据库、源码或管理接口。只向可信客户端授权，工具返回的名称与依赖信息也可能被客户端传给外部模型。
- **审计**　桌面端可查看最近 100 条事件，按允许或拒绝筛选。记录授权标识、操作类型、合法项目标识、结果和时间。未知方法名、客户端自报名称、请求参数、令牌和返回正文不进入事件。管理授权时清理该工作区超过 90 天的记录。审计无法落盘时不交付查询数据。

#### 只读工具

| 工具 | 输入 | 结果 |
|---|---|---|
| firem_list_projects | 可选 query | 授权项目名称、UUID、休眠状态及组件数 |
| firem_get_project | projectId | 组件标识、目录末级名称、技术栈与导入时间 |
| firem_list_environments | projectId | 环境标识、运行时、兼容性、依赖数量和检查时间 |
| firem_list_dependencies | projectId、environmentId，可选 query | 经筛选的包名、声明、锁定与安装版本、差异状态，需依赖权限 |
| firem_diagnose_dependencies | projectId、environmentId | 缓存冲突、引入约束和本地修复建议，最多 60 条，需依赖权限 |

除诊断外均可传 offset 和 limit，默认每页 50 条，最多 100 条。nextOffset 为空时读取结束。时间使用 Unix 秒。环境和依赖来自上次检查，索引缺失时环境列表为空。外部请求不读取源码、不扫描、不调用模型、不执行安装或恢复。需要新数据时请在桌面端重新检查。包名和版本会经过敏感内容筛选，部分值可能隐藏。

服务进程使用 firem-service.exe 工作区 数据目录 mcp，经 [MCP 标准输入输出传输](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) 逐行收发 JSON-RPC，单条输入上限 64 KiB，无网络监听。支持 [初始化与版本协商](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)、ping、tools/list 和 tools/call。MCP 模式只使用现有 v9 索引，不创建或迁移数据库。管理端 v1.mcp 的 list、issue 和 revoke 仅在本机管理接口提供。配置客户端时请保留末尾的 mcp 参数，勿连接默认管理接口。

受限 CLI 使用相同工具和授权，参数从标准输入读取。以下示例在独立 PowerShell 7 会话运行，先打开桌面端选定工作区。

~~~powershell
$service = (Resolve-Path .\target\debug\firem-service.exe).Path
$data = Join-Path $env:LOCALAPPDATA 'dev.firem.desktop'
$workspace = Get-Content -Raw (Join-Path $data 'workspace.txt')
$previous = $env:FIREM_MCP_TOKEN
try {
    $env:FIREM_MCP_TOKEN = Read-Host '只读令牌' -MaskInput
    $projects = '{}' | & $service $workspace $data mcp-call firem_list_projects | ConvertFrom-Json
    if ($projects.items.Count) {
        $query = @{projectId=$projects.items[0].id} | ConvertTo-Json -Compress
        $query | & $service $workspace $data mcp-call firem_list_environments
    }
} finally {
    $env:FIREM_MCP_TOKEN = $previous
}
~~~

### v0.6 AI 辅助

项目详情 → AI 辅助。新项目默认 L0，模型调用关闭。选择 Python 或 Node.js 环境后，可直接点击「本地诊断」，从本机的运行时要求、依赖声明、锁定版本和安装记录生成建议。静态检查不调用模型。

1. 在「模型配置」中为当前项目设置一个接收方、模型 ID、权限上限、过去 24 小时的最大请求次数和单次输出 token 上限。支持本机 Ollama、DeepSeek API、OpenAI 兼容的 Chat Completions 和通过 Responses API 使用 Codex 模型。按服务实际支持的模型填写 ID。Codex 使用云端 API 密钥，不读取 CLI 登录信息或启动本地 Agent。
2. 项目与模型权限取更严格者。L0 禁止调用。未核实的接收方最高 L1，发送筛选后的运行时版本、包数量、最多 60 条冲突证据等元数据，其中可能包含内部包名。核实地址后最高 L2，可另选最多 40 行源码。核实的 DeepSeek 官方端点可设置 L3，最多 120 行。切换地址请重新核实。HTTP 仅限 127.0.0.1 或 IPv6 回环，其他地址要求 HTTPS。模型服务本身仍可能联网。
3. 点击「预览外发内容」检查接收方、模型、上下文和完整请求体。源码默认不选，可按当前组件相对路径和行号指定一个普通 UTF-8 源文件，文件最多 512 KiB，片段最多 8 KiB。拒绝链接、跨组件路径、隐藏目录、常见依赖目录及疑似敏感片段。自动检查无法识别所有秘密，请人工复核。源码需要额外勾选确认，拒绝不会发送。每次审批单独授权，有效期 10 分钟。发送前重查配置版本与请求内容指纹。
4. 模型仅返回诊断说明与版本建议。符合本地校验的建议可点击「预览离线修复」，进入原有离线依赖变更流程。请在对应环境的「安全变更」检查差异、风险与阻断项。执行仍需单独批准。模型没有命令执行或文件修改权限。
5. 每次请求独立发送，不跟随重定向，不自动切换服务。失败的发送也占用请求额度。在项目详情的「权限与服务」查看 AI 审批记录。请求上限不能保证实际费用。审批摘要保留 90 天，访问 AI 功能时清理。请勿在地址或模型 ID 中填写凭据。
6. Windows 上密钥经当前用户 DPAPI 加密，关联项目 UUID 和接收地址。更换端点或服务时不会沿用旧密钥。AI 审计表只保留请求摘要及指纹，不保存源码、提示词、密钥或回答正文。移除项目会删除其模型配置。服务提供方的保留策略由其自行决定。

服务方法 v1.ai 使用项目 id。action=get 读取配置和审批记录，save 携带 revision、config 和可选 key，省略 key 表示保留同一接收方的密钥，空串清除。local 和 preview 使用 selection，包含 directory、scope 和可选 source（path、start、end）。decide 传 planId 与 approve。批准时需要原 selection，包含源码时另传 approveSource=true。

### v0.5 资源中心与空间管理

打开侧栏「资源中心」，从按空间占用排序的列表选择项目，点击「重新读取」读取最新磁盘状态。只统计当前工作区已导入项目的目录树。嵌套项目和组件单独归属，明细显示文件长度，汇总按卷和文件标识去除硬链接重复引用。占用为逻辑大小估算，不包含应用数据目录。无法读取或重定向的路径会标记，统计可能偏低。

- 勾选同一个项目下的缓存，点击「预览清理」，逐项核对路径和大小后确认。支持组件根目录有对应源码的 CPython __pycache__、独立 npm 环境的 node_modules/.cache/webpack 和项目 .npmrc 显式设置 cache=./.npm 或 cache=.npm 时的 .npm/_cacache。只接受识别出的目录结构。清理会永久删除这些缓存，可能影响后续离线构建。用户级缓存、FIREM 离线包、Docker 数据卷和未知目录不提供清理入口。
- 点击「预览休眠」检查项目的独立 .venv、venv 和 node_modules。服务会保存完整环境快照、试还原并校验文件，再释放环境目录。包含内部恢复点、硬链接、目录联接或共享安装的环境会阻止操作。源码与项目清单保留。快照未加密，验证过程还需临时空间，实际净释放量取决于压缩和去重。操作前请检查敏感文件、关闭占用目录的程序，确认没有其他项目通过外部配置引用这些目录。
- 休眠期间保留项目、组件及快照引用。先在资源中心「预览唤醒」，再重新导入、移除或变更环境。唤醒按原路径离线重建并校验文件，保留当前清单和锁文件，有变化时会在预览中提示。原路径已有不同内容时请先移开，避免覆盖。唤醒后可在快照历史中管理休眠快照。外部解释器、系统工具及文件权限等限制同 v0.4。
- 审批只使用一次，15 分钟有效。执行时重新检查资源和内容指纹。多目录清理中断时已清理的缓存不会回滚，重新盘点并检查同级 .firem-clean- 目录。休眠中断后若显示休眠中，可重新唤醒，并核对同级 .firem-sleep- 目录。请同时备份两份数据库。
- 服务方法 v1.resources 通过 action=list 盘点。action=preview 传项目 id 和 operation（clean、sleep 或 wake）。clean 还需 items 数组，每项使用盘点返回的 directory 和 scope。action=decide 传 planId 和布尔值 approve。服务从当前工作区索引重新解析路径。

### v0.4 快照与环境方案

打开项目详情，进入「快照与方案」，先选择组件和环境目录。一个组件内的 .venv、venv 和 node_modules 独立管理。仅支持 Windows 本地独立 Python 虚拟环境和 npm 目录，不支持含符号链接、目录联接或共享安装的布局。

1. 输入名称并保存快照。首次保存会建立「默认」方案。快照记录环境目录中的文件内容、相对路径、空目录、已安装包版本、运行时信息以及依赖清单和锁文件的指纹。v0.3 的内部恢复目录单独保留。
2. 选择历史快照和对比目标，点击「对比差异」。目标默认为当前环境，显示包的增删和版本变化、配置指纹差异及文件列表。
3. 在历史快照选择「预览恢复」，核对目标路径和变化后确认。服务先在临时目录重建并校验内容，再保存恢复前快照、复核基线、切换目录并验证。若整个环境已丢失，仍可从原项目和组件的历史快照离线重建。恢复到标注「目录不存在」的保护状态会移走当前目录。
4. 从任意有内容的历史快照创建方案，也可复制、重命名或删除未激活的方案。复制使用该方案上次保存的状态。切换方案前会保存离开时的环境。不同方案共享同一工作路径，依次激活，不会同时运行两套安装目录。切换前请关闭占用环境的程序。
5. 自动快照默认关闭，首次手动保存后可按环境开启。检查项目发现内容变化时生成快照，每项目保留最近 50 份自动快照，方案引用和待审批计划的来源额外保留。手动快照和恢复前保护快照不会自动过期。当前方案不能删除，删除其他方案不会删除其历史快照。

**恢复边界**　只恢复所选环境目录的文件内容和结构，不改项目源码、清单、锁文件、系统 Python 或 Node.js。Windows 权限、时间戳和硬链接关系不会重建。虚拟环境仍依赖原有基础解释器及路径，不保证跨机器可运行。恢复验证不执行归档程序。运行时或配置不同可能需要另外处理。

**存储与隐私**　索引在 firem.sqlite，快照内容在同一应用数据目录的 snapshots.sqlite，按 1 MiB 分块、SHA-256 去重并使用 zlib 压缩。备份时退出应用并同时保留两份数据库。内容未加密，服务遇到部分常见凭据文件或密钥会拒绝快照，无法识别任意文件内的密钥。请在保存前检查敏感信息。移除项目后快照不会自动删除，新 UUID 无法通过原项目入口访问旧记录。

**恢复副本**　每次恢复或切换会保留原目录为同级 .firem-before-计划UUID。完整副本占用额外磁盘空间，不会随历史快照删除，勿提交到版本库。若操作异常中断，检查历史中的恢复前保护快照、原目录副本和目标路径。应用不会自动重放。当前环境发生外部变化、审批过期或快照校验失败时需重新核对，不能强制覆盖。

服务接口 v1.snapshot 以项目 id 和 action 调用。list 查询项目快照、方案、自动记录设置和操作状态。其他动作需附带 directory 和 scope。save 保存命名快照，compare 接受 from 与可选的 to，preview 接受 snapshotId 或 profileId，decide 要求 planId 与显式 approve。新预览会使同一环境的上一份待审批计划失效。profile 支持 create、copy、rename、delete，automatic 设置 enabled，delete 删除快照时要求 confirm 为 true。

### v0.3 依赖诊断与安全变更

进入项目详情，在对应组件和环境下查看「依赖诊断」。声明、锁定、运行时和已解析的上游约束分别比较。不同环境的版本独立判断。当前只检查可读取的已安装关系，不进行完整的共享环境求解或全局污染检测。

1. 点击「新建变更」，填写包名和精确版本，或选择卸载。一个环境可合并最多 20 个不同包。预览会读取安装目录并计算 SHA-256，保存计划到本地数据库，目标项目保持不变。
2. 核对目标目录、版本变化、引入方、工具、联网选择、风险和恢复位置。未一起调整的已知上游依赖若不再满足，会阻止执行。直接声明、锁定漂移和运行时差异会提示风险。审批前不会下载新包，因此无法预先确认所有新依赖。
3. 选择「拒绝计划」或「批准并执行」。批准仅对该项目的特定计划有效。服务独占锁定目标环境，复核基线，在副本中准备变更，再检查目标文件、清单、锁定及工具版本指纹。副本或复核失败时不提交。变更后再次读取包元数据，检查目标版本和新引入的依赖冲突。
4. 已验证计划可点击「恢复到变更前」并再次确认。恢复整个安装目录，只有原始恢复点和当前安装目录都符合保存的内容指纹时才允许恢复。若原目录不存在，恢复时会将新目录移开。

**当前只变更本地安装状态，清单与锁文件不会更新。** 重新安装可能覆盖本次变更。检查仅基于元数据，不保证代码可运行。大目录的复制和完整校验需要时间和额外空间。

| 目标 | 支持范围 | 限制 |
|---|---|---|
| Python | 独立 .venv 或 venv 的 Lib/site-packages，使用工作区外 PATH 中的 Python 和 pip 准备纯 Python wheel | 不自动安装传递依赖。仅处理有安全 RECORD 且文件归属明确的卸载，不支持外部脚本、共享安装、复杂目录映射和管理工具自身 |
| JS/TS | 独立 npm node_modules，使用工作区外 Node.js 和 npm，按嵌套方式准备目标包 | 禁用安装脚本和命令链接。不会刷新已有命令链接。pnpm、Yarn、识别到的工作区共享布局和含链接的安装目录只读 |

默认离线。Python 使用应用数据目录下的 wheels，npm 使用独立的 npm-cache。若本地缺少包，可在新建计划时勾选允许访问公共包源，审批后使用 PyPI 或 npm 公共仓库。请核对包名，避免将私有包名提交给公共源。每次工具调用超时为 120 秒。不会在项目目录中调用解释器或执行项目安装脚本。

**恢复点保存在原安装目录旁。** 切换时原目录重命名为 .firem-restore-计划UUID，恢复后移出的目录为 .firem-replaced-计划UUID。扫描会跳过这些目录。npm 项目中这些副本可能出现在 Git 未跟踪文件里，请勿提交。恢复点不会自动清理。移除项目后原项目的审批历史不再从项目库访问，需要先完成恢复。若切换时异常中断，历史显示最后阶段，服务不会自动重放。请检查目标目录与恢复目录后再决定如何处理。

服务接口沿用工作区和项目 UUID 边界。v1.preview 接收 id、directory、scope、changes 和 offline。每项变更包含 name 和 version，卸载时必须显式传入 null。v1.decide 接收 id、planId 和 approve 布尔值。v1.history 按 id 查询历史，v1.restore 要求 id、planId 和 approve 为 true。审批只读取已保存的计划内容。v1.decide 和 v1.restore 可传 includeInspection=true，在变更后检查成功时同时返回 inspection，供原生界面直接刷新。客户端应核对返回的 status，执行失败也可能返回含 failed 状态的正常响应。

### v0.2 运行时与依赖

在项目详情查看「运行时与依赖」。打开时先读取上次索引，再按组件重新检查。可按包名搜索、筛选「仅看差异」「未验证」「直接声明」「已安装」，展开行查看证据文件、引入方和一条可追溯到直接声明的引入路径。已有组件新增生态后可重建索引，或重新扫描并导入。

- Python 分别读取组件本地 .venv 和 venv 的 pyvenv.cfg、解释器路径与 site-packages 中的 dist-info/METADATA。按规范归一化包名，以 PEP 440 比较 requirements.txt 的普通声明和 pyproject.toml 的 project.dependencies，提取 uv.lock、poetry.lock 中的版本。运行时要求优先读取 requires-python，回退到简单数字形式的 .python-version。
- JS/TS 读取 Windows PATH 首个 node.exe 的文件版本，与 engines.node 或数字形式的 .nvmrc、.node-version 比较。解析 package.json、npm package-lock.json 和 pnpm-lock.yaml 当前目录的直接依赖锁定版本。检查 node_modules 的包清单，沿 dependencies 查找嵌套安装及本地 pnpm 存储内的依赖。比较使用 npm 语义化版本规则。
- 已安装列反映磁盘包元数据。符合表示读到的版本满足可比较的约束或锁定版本。仅已安装表示缺少可比较的声明和锁定记录。缺少安装目录、检测到部分元数据损坏、依赖带条件或来源不受支持时，无法确认的项显示未验证。差异只针对当前组件和环境。未执行解释器、包管理器或项目脚本，也未验证包可导入性。
- 单份依赖元数据读取上限为 8 MiB。一般配置摘要上限为 256 KiB。跳过链接及重解析点，仅在读取 pnpm 包时允许指向当前组件 node_modules/.pnpm 内部的包链接。暂不完整解析跨目录工作区提升、系统级 Python 包、Python 条件标记、可选依赖或多版本锁定分支。间接依赖关系仅覆盖能从本地元数据解析的部分。
- v1.inspect 刷新当前项目的索引，v1.dependencies 只读上次结果，两者共享 environments、checkedAt 和 cached 字段。重新导入会清除被替换组件的旧索引，移除项目会级联删除对应索引。

在 PowerShell 中使用桌面版同一工作区和索引查询。下例检查列表中第一个项目，命令输出 JSON。

```powershell
$data = Join-Path $env:LOCALAPPDATA 'dev.firem.desktop'
$workspace = Get-Content (Join-Path $data 'workspace.txt') -Raw
$service = '.\target\debug\firem-service.exe'
$projects = & $service $workspace $data list | ConvertFrom-Json
if ($projects.components.Count -gt 0) {
    $projectId = $projects.components[0].id
    & $service $workspace $data inspect $projectId
    & $service $workspace $data dependencies $projectId
}
```

「从项目库移除」需再次确认。移除清除该项目及其组件的索引、标签和收藏，保留磁盘上的源码与环境。再次导入会分配新 UUID。

### 验证

构建后在 Windows 交互会话中运行 `.\desktop\smoke.ps1`，加 `-Portable` 验证发布包。测试在隔离工作区验证扫描、导入、项目管理、审批、恢复、权限与高级页面。运行 `.\desktop\acceptance.ps1` 验证千项目交互、进程树内存与托盘操作。

运行 python crates/service/tests/automation_smoke.py 在临时工作区启动真实监听进程，验证连写合并、增量索引、定时补跑、单实例、中断重试与停用监听。不会安装系统服务。

运行 python crates/service/tests/mcp_smoke.py 验证隔离授权、stdio 握手、CLI、缓存诊断、撤销和审计。安装 Python mcp 1.x SDK 后可加 --sdk 检查客户端兼容性，加 --extension 可用 Node.js 模拟 VS Code 界面并通过扩展调用真实服务。重新打包扩展时在 vscode 目录运行 vsce package --no-dependencies --allow-missing-repository --skip-license --out ../target/firem-readonly-0.7.0.vsix。

运行 python crates/service/tests/ai_smoke.py 可用本机回环接收方与模拟密钥验证源码审批、拒绝、端点变更、额度、重定向拦截、结构化修复建议和审计脱敏。测试不会联系外部模型。

运行 python crates/service/tests/snapshot_smoke.py 可在隔离工作区新建虚拟环境，归档后移除样例环境，离线恢复并验证文件内容和 pip。

运行 python crates/service/tests/changes_smoke.py 可在临时目录使用自制 wheel 测试真实 pip 的安装、升级、降级、卸载与恢复。加 --npm-cache 参数传入仅用于测试且包含 picocolors 1.1.0、1.1.1 的专用 npm 缓存目录，可同时验证 npm。测试复制此缓存并全程离线。

发行桌面使用 .NET Framework WPF、Windows Forms 托盘组件与 Rust 服务。历史前端源代码保留供对照，不参与默认构建或发行。

## 单独运行服务

需要 Rust、Cargo 和匹配的 C 工具链。已验证 Rust 1.88.0 x86_64-pc-windows-gnu 与 MinGW-w64。本机可先在 PowerShell 当前会话中启用项目内工具链。

```powershell
$env:Path = "$PWD\.tools\local\bin;$env:Path"
$env:CARGO_HOME = "$PWD\.tools\cargo"
cargo test --locked
```

以下命令创建独立的临时工作区和数据目录，演示预览、选择导入和读取索引。

```powershell
$demo = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path "$demo\work\api","$demo\work\web","$demo\data" | Out-Null
Set-Content "$demo\work\api\main.py" "# demo"
Set-Content "$demo\work\web\package.json" "{}"
@'
{"jsonrpc":"2.0","id":1,"method":"v1.scan"}
{"jsonrpc":"2.0","id":2,"method":"v1.import","params":{"components":[{"directory":"api","project":"api"}]}}
{"jsonrpc":"2.0","id":3,"method":"v1.list"}
'@ | cargo run --locked -p firem-service -- "$demo\work" "$demo\data"
```

## 服务边界

- 当前开发入口通过标准输入输出交换单行 UTF-8 JSON-RPC 2.0 消息。进程绑定一个现有工作区和一个工作区外的专用数据目录，不监听网络。桌面端按请求启动同目录的服务进程，Windows 受限命名管道尚未实现。
- `v1.scan` 只检查文件名和目录结构。返回相对目录、建议项目和识别依据。按最近的仓库或上层组件分组。无清单 Python 和 JS/TS 脚本按目录识别，每种语言展示一个文件名，已有组件下的普通源码子目录不单独列出。访问失败时整次扫描报错。
- `v1.import` 只处理提交的组件，允许将项目设为候选中的上级项目或组件目录，也可设为组件自身。路径须与扫描结果完全一致。重新扫描后按目录校验，事务写入 SQLite，未提交的已有组件保留。重复导入同一路径保留项目 UUID。尚未支持移动重关联。
- `v1.list` 读取当前工作区缓存，每行对应一个组件，id 为所属项目 UUID，checkedAt 为导入或更新组件时的 Unix 秒数。数据目录内的 firem.sqlite 使用 WAL，当前结构版本为 9。从版本 1 至 8 升级时，在数据目录生成带原版本号和 UUID 的 SQLite 备份，然后在事务内迁移。
- 管理方法的 params.id 均为当前工作区内的项目 UUID。v1.update 接受 tags 数组或 favorite 布尔值，v1.inspect 返回各组件的静态检查结果，v1.open 可传已导入的组件相对路径 directory，v1.remove 要求 confirm 为 true。
- 直接依赖 rusqlite 使用 MIT 许可证，内置 SQLite 为公有领域。serde、serde_json、toml 和 uuid 可选 MIT 或 Apache-2.0。具体版本见 Cargo.lock。

- 分块压缩使用 flate2（MIT 或 Apache-2.0）。内容指纹使用 sha2（MIT 或 Apache-2.0）。依赖解析使用 pep440_rs（Apache-2.0 或 BSD-2-Clause）、node-semver（Apache-2.0）、serde_yaml_ng（MIT）及 windows-sys（MIT 或 Apache-2.0）。
