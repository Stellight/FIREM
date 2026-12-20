<div align="center">
  <img src="docs/assets/firem.svg" width="96" alt="FIREM">
  <h1>FIREM</h1>
  <p><strong>在 Windows 上管理 Python 和 Node.js 开发环境</strong></p>
  <p>
    <a href="https://github.com/Stellight/FIREM/releases/tag/v1.0.0-rc.14"><img alt="v1.0 RC14" src="https://img.shields.io/badge/pre--release-v1.0_RC14-006D78"></a>
    <img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-277DB1">
    <a href="docs/adr/0002-native-only.md"><img alt="WPF + Rust" src="https://img.shields.io/badge/WPF-%2B_Rust-237E84"></a>
    <a href="https://github.com/Stellight/FIREM/actions/workflows/signpath-preview.yml"><img alt="Windows review build" src="https://github.com/Stellight/FIREM/actions/workflows/signpath-preview.yml/badge.svg?branch=main"></a>
    <a href="LICENSE"><img alt="Apache 2.0" src="https://img.shields.io/badge/license-Apache_2.0-495D68"></a>
  </p>
  <p><strong>简体中文</strong> · <a href="README.en.md">English</a> · <a href="docs/USER-GUIDE.zh-CN.md">图文使用说明</a> · <a href="https://github.com/Stellight/FIREM/releases/tag/v1.0.0-rc.14">下载 RC14</a> · <a href="https://github.com/Stellight/FIREM/issues">反馈问题</a></p>
</div>

几个月后重新打开一个项目，哪个虚拟环境还在用？依赖和清单差了几个版本？FIREM 把项目、运行时和已安装的包放在同一个本地工作台里，让你在修改环境前先看清差异。

![项目库中的示例 Python 与 JavaScript 项目、收藏和标签](docs/assets/library.png)

## 从发现项目到恢复环境

1. **找到项目**　扫描工作区，勾选要导入的组件。按 **Ctrl + K** 搜索项目名、技术栈或标签，也可以直接用 VS Code 打开项目。
2. **定位差异**　在「环境与依赖」中识别 Python 虚拟环境和 Node.js 运行时，核对声明版本与已安装版本，查看冲突原因。
3. **审批修复**　在「安全变更」中预览执行计划，确认后再执行。完成后可查操作记录，必要时使用恢复点。
4. **重用环境**　对比历史快照，管理多套环境方案。在资源中心预览缓存清理或项目休眠，释放空间后可按需唤醒项目。

![项目详情中的环境概览、快照与方案和安全变更入口](docs/assets/overview.png)

截图使用示例数据。WPF 桌面直接调用 Rust 服务，无需 WebView2。可选功能包括 Everything 搜索、文件监听、增量索引、定时检查和授权范围内的只读 MCP 查询。AI 默认关闭，向模型发送源码片段需要单独审批。

## Installation and removal

**RC14 为测试预发布版。** 已在 Windows 11 x64 上测试，需要 .NET Framework 4.8。Windows 10 和受限服务账户仍待完整验证。建议先用示例项目试用。

| 下载 | 使用方式 |
| --- | --- |
| [安装版 EXE](https://github.com/Stellight/FIREM/releases/download/v1.0.0-rc.14/FIREM-1.0.0-rc.14-setup.exe) | 安装至当前用户的 `%LOCALAPPDATA%\Programs\FIREM`，从开始菜单启动。 |
| [便携版 ZIP](https://github.com/Stellight/FIREM/releases/download/v1.0.0-rc.14/FIREM-1.0.0-rc.14-portable.zip) | 解压至工作区外的可写目录，保留 `portable.flag`，运行 `firem-desktop.exe`。 |

> 两个包均无 Windows Authenticode 发布者签名，系统可能提示未知发布者。下载后用 PowerShell 的 `Get-FileHash <文件路径> -Algorithm SHA256` 对照 [SHA256SUMS.txt](https://github.com/Stellight/FIREM/releases/download/v1.0.0-rc.14/SHA256SUMS.txt)。校验值用于检查文件完整性。随附的 `.sig` 使用本次构建的临时密钥，不能作为正式更新凭据。

**卸载**　从托盘退出并停止后台任务。单独注册过 Windows 服务时，请管理员先停止并移除服务。安装版删除对应版本目录与开始菜单快捷方式，共享数据保留在 `%LOCALAPPDATA%\dev.firem.desktop`。便携版先备份 `FIREM-Data`，再移除解压目录。无需删除项目或开发环境。

## 从源码构建

使用 Windows x64、PowerShell 7、.NET Framework 4.8 和 Rust。MSVC 工具链需要 Windows SDK，GNU 工具链需要 MinGW-w64 和 `windres`。

```powershell
cargo test --locked --workspace
./build-desktop.ps1 -Release
./target/release/firem-desktop.exe
```

[使用与开发指南](GUIDE.zh-CN.md) · [发布检查单](packaging/RELEASE.md) · [Code signing policy](CODE_SIGNING.md) · [Privacy policy](PRIVACY.md)

---

FIREM 全称为 Firefly Runtime Environment Manager。Firefly 取意于《崩坏：星穹铁道》中的流萤，桌面配色参考了她的[衣饰](https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/image/character_portrait/1310.png)与[虹膜](https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/image/character_preview/1310.png)。

由 [@Stellight](https://github.com/Stellight) 维护，采用 [Apache-2.0](LICENSE) 许可证。
