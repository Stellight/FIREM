<div align="center">
  <img src="docs/assets/firem.svg" width="96" alt="FIREM">
  <h1>FIREM</h1>
  <p><strong>Manage Python and Node.js environments on Windows</strong></p>
  <p>
    <a href="https://github.com/Stellight/FIREM/releases/tag/v1.0.0-rc.14"><img alt="v1.0 RC14" src="https://img.shields.io/badge/pre--release-v1.0_RC14-006D78"></a>
    <img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-277DB1">
    <a href="docs/adr/0002-native-only.md"><img alt="WPF + Rust" src="https://img.shields.io/badge/WPF-%2B_Rust-237E84"></a>
    <a href="https://github.com/Stellight/FIREM/actions/workflows/signpath-preview.yml"><img alt="Windows review build" src="https://github.com/Stellight/FIREM/actions/workflows/signpath-preview.yml/badge.svg?branch=main"></a>
    <a href="LICENSE"><img alt="Apache 2.0" src="https://img.shields.io/badge/license-Apache_2.0-495D68"></a>
  </p>
  <p><a href="README.md">简体中文</a> · <strong>English</strong> · <a href="docs/USER-GUIDE.zh-CN.md">Illustrated guide (中文)</a> · <a href="https://github.com/Stellight/FIREM/releases/tag/v1.0.0-rc.14">Download RC14</a> · <a href="https://github.com/Stellight/FIREM/issues">Report an issue</a></p>
</div>

Returning to a project after a few months? Find its virtual environment, compare installed packages with the manifest and review what would change before you run a fix. FIREM keeps the project library and dependency index on your PC.

![Project library with sample Python and JavaScript projects, favorites and tags](docs/assets/library.png)

## From discovery to recovery

1. **Find a project.** Scan a workspace, select components to import, then press **Ctrl + K** to search by name, stack or tag. Open a project directly in VS Code.
2. **Inspect dependencies.** Identify Python virtual environments and Node.js runtimes. Compare declared and installed versions and investigate conflicts.
3. **Review a fix.** Preview the change plan and approve execution. Check the operation history and use a recovery point if needed.
4. **Revisit an environment.** Compare snapshots, manage multiple configurations and preview cache cleanup or project hibernation before reclaiming disk space.

![Project drawer with environment summary, snapshots and change review](docs/assets/overview.png)

Screenshots use sample data and show the Chinese interface. The WPF desktop uses a Rust service and requires no WebView2. Optional tools include Everything search, file watching, incremental indexing, scheduled checks and scoped read-only MCP queries. AI is off by default. Sending source excerpts requires separate approval.

## Installation and removal

**RC14 is a pre-release for testing.** Tested on Windows 11 x64 with .NET Framework 4.8. Windows 10 and restricted service accounts still need full validation. Start with a sample workspace.

| Download | Getting started |
| --- | --- |
| [Installer EXE](https://github.com/Stellight/FIREM/releases/download/v1.0.0-rc.14/FIREM-1.0.0-rc.14-setup.exe) | Installs under `%LOCALAPPDATA%\Programs\FIREM`. Launch from the Start menu. |
| [Portable ZIP](https://github.com/Stellight/FIREM/releases/download/v1.0.0-rc.14/FIREM-1.0.0-rc.14-portable.zip) | Extract to a writable folder outside the workspace. Keep `portable.flag` and run `firem-desktop.exe`. |

> Both packages lack Windows Authenticode signatures. Windows may report an unknown publisher. Compare `Get-FileHash <path> -Algorithm SHA256` in PowerShell with [SHA256SUMS.txt](https://github.com/Stellight/FIREM/releases/download/v1.0.0-rc.14/SHA256SUMS.txt). Checksums verify file integrity. The `.sig` files use a disposable build key and cannot authenticate production updates.

**Removal** — Exit FIREM from the tray, stop background tasks and have an administrator remove any separately registered service. Remove the installed version folder and its Start menu shortcut. Shared data stays in `%LOCALAPPDATA%\dev.firem.desktop`. For portable builds, back up `FIREM-Data` before removing the extracted folder. Keep your projects and environments.

## Build from source

Use Windows x64, PowerShell 7, .NET Framework 4.8 and Rust. Install the Windows SDK for MSVC or MinGW-w64 with `windres` for GNU.

```powershell
cargo test --locked --workspace
./build-desktop.ps1 -Release
./target/release/firem-desktop.exe
```

[Detailed guide (Chinese)](GUIDE.zh-CN.md) · [Release checklist (Chinese)](packaging/RELEASE.md) · [Code signing policy](CODE_SIGNING.md) · [Privacy policy](PRIVACY.md)

---

FIREM stands for Firefly Runtime Environment Manager. The name and palette draw inspiration from Firefly in *Honkai: Star Rail*, especially her [outfit](https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/image/character_portrait/1310.png) and [eyes](https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/image/character_preview/1310.png).

Maintained by [@Stellight](https://github.com/Stellight) under [Apache-2.0](LICENSE).
