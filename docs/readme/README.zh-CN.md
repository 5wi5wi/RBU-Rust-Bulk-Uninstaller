<div align="center">
  <img src="../../assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>批量卸载 Windows 软件、清理残留项，让你的电脑保持整洁。</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>面向 Windows 10 和 11（x64 &amp; Arm64）的 Bulk Crap Uninstaller 快速原生 Rust 重写版。</p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/github/v/release/5wi5wi/RBU-Rust-Bulk-Uninstaller?style=for-the-badge&amp;logo=github&amp;logoColor=white&amp;label=Latest%20Release" alt="Latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases"><img src="https://img.shields.io/github/downloads/5wi5wi/RBU-Rust-Bulk-Uninstaller/total?style=for-the-badge&amp;logo=github&amp;logoColor=white&amp;label=Downloads" alt="Total downloads"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/5wi5wi/RBU-Rust-Bulk-Uninstaller/ci.yml?branch=main&amp;style=for-the-badge&amp;logo=githubactions&amp;logoColor=white&amp;label=CI" alt="CI build status"></a>
    <a href="#installation"><img src="https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20ARM64-0078D4?style=for-the-badge&amp;logo=windows11&amp;logoColor=white" alt="Platform: Windows x64 and ARM64"></a>
    <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-3da639?style=for-the-badge&amp;logo=opensourceinitiative&amp;logoColor=white" alt="License: MIT or Apache-2.0"></a>
    <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Built_with-Rust-000000?style=for-the-badge&amp;logo=rust&amp;logoColor=white" alt="Built with Rust"></a>
    <a href="https://rustyard.store/apps/rbu/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard" height="28"></a>
  </p>
  <p>
    <a href="../../README.md">English</a> ·
    <a href="README.uk.md">Українська</a> ·
    <strong>简体中文</strong> ·
    <a href="README.tr.md">Türkçe</a> ·
    <a href="README.hi.md">हिन्दी</a> ·
    <a href="README.es.md">Español</a> ·
    <a href="README.ar.md">العربية</a> ·
    <a href="README.fr.md">Français</a> ·
    <a href="README.pt.md">Português</a> ·
    <a href="README.id.md">Bahasa Indonesia</a> ·
    <a href="README.ru.md">Русский</a>
  </p>
  <!-- Pending listings: uncomment each line once the package is live.
    <img src="https://img.shields.io/badge/Scoop-RBU-2f81f7?style=for-the-badge" alt="Scoop">
    <img src="https://img.shields.io/badge/WinGet-RBU-0078D4?style=for-the-badge" alt="WinGet">
  -->
</div>

---

RBU 是 [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller) 的独立、洁净室 Rust 重写版。它以自包含的原生二进制文件形式发布（不依赖 .NET 运行时、WebView2、后台服务，也不含遥测），同时提供采用 Fluent 风格的 `egui` 桌面应用和共享同一引擎的脚本化 CLI。

> [!NOTE]
> RBU 的灵感来自 BCU，但与 Klocman 或 BCU 项目均无关联，也未获得其认可。

## 截图

| 深色 | 浅色 |
| --- | --- |
| ![RBU 深色主题](../../assets/screenshot-dark.png) | ![RBU 浅色主题](../../assets/screenshot-light.png) |

<details>
<summary>更多界面截图（启动管理器、残留项、设置）</summary>

| 启动管理器 | 向导残留项 | 设置 |
| --- | --- | --- |
| ![启动管理器](../../assets/screenshot-startup-dark.png) | ![向导残留项](../../assets/screenshot-leftovers-dark.png) | ![设置](../../assets/screenshot-settings-dark.png) |

</details>

### RBU 与 BCU 对比

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## 亮点

- **11 种语言的 GUI：** 支持 English、Українська、简体中文、Türkçe、हिन्दी、Español、العربية、Français、Português、Bahasa Indonesia 和 Русский 的零依赖实时切换，并提供相应文字字体的回退与阿拉伯语 RTL 支持。
- **14 个来源的并行发现：** 注册表（HKLM/HKCU 32 位和 64 位）、MSI、Store/MSIX、WinGet、Scoop、Chocolatey、Steam、Epic、GOG、EA App、Ubisoft Connect、孤立应用，以及自定义便携文件夹；还可按需启用 Windows 功能和更新。
- **现代 Fluent UI：** 四区布局、启动管理器、分组的虚拟化表格、磁盘占用树形图、滑出式检查器、按相关性排序的搜索，以及无闪烁的深色/浅色/系统主题。
- **智能批量卸载与强制卸载：** 交互式优先排序、按需启用并行的非 MSI 运行、可识别 Chromium 的退出检查、前置/后置钩子、**重试** / **终止卡住的进程**，以及针对损坏卸载程序的**强制卸载**。
- **安全的残留项与隔离区清理：** 对文件和注册表清理进行置信度评分并设置审查防护，提供经 SHA-256 验证的隔离区、回收站回退机制，以及经认证的 `.reg` 备份。
- **快速排查与高级工具：** 签名检查、磁盘占用缓存、跨搜索选择、标签、**目标窗口**匹配、`.rbul`/`.bcul` 预设、资源管理器上下文菜单、卸载历史，以及已验证的更新。

## 安全优先

在分享敏感细节之前，请阅读 [私下报告指南](../../SECURITY.md)。对于常规修复，请参阅 [贡献指南](../../CONTRIBUTING.md)。

- **默认以非提升权限启动：** 仅当要移除所有用户的应用、HKLM 注册表项或创建还原点时，才会提升权限并以管理员身份运行。可选启用的 **设置 → 常规 → 始终以管理员身份启动** 会在 GUI 打开时请求 UAC；取消后仍以非提升权限继续运行。
- **隔离区：** 请使用同一账户和相同的权限级别进行还原。普通会话将用户数据存放在 `%LOCALAPPDATA%\rbu\quarantine`。提权会话使用 `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`。较早的用户批次无法在提权状态下还原。跨卷清理需要经确认的回收站转移。 `%ProgramData%\RBU-Recovery-v1\<SID>` 下的机器恢复数据不会由 `/PURGEDATA` 或 `rbu self-clean --all` 删除；请在提权会话中使用 `rbu quarantine purge BATCH_ID --machine --yes` 明确清除选定的机器批次。
- **注册表备份：** 还原 HKCU 无需提权。对于 HKLM，请以管理员身份预览批次，并使用 `rbu quarantine restore BATCH_ID --machine --yes` 确认。还原会保留注册表视图并跳过相同的值。出现冲突值时，受影响文件会回滚。
- **严格防护：** 包括系统路径拒绝列表、共享残留项保护及通用名称防护，并严格禁止对已保护、系统、Store/AppX、游戏启动器、MSI 和系统根目录条目执行强制卸载。
- **内存安全：** `rbu-core`、`rbu-cli` 和 `rbu-gui` 强制启用 `#![forbid(unsafe_code)]`；所有 Win32/WinRT FFI 均隔离在 `rbu-win32` 中。
<a id="installation"></a>

## 安装

从 [GitHub Releases](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest) 下载最新版本：

| 平台 | 安装包 | 便携 ZIP |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **安装包：** 支持按用户安装（无需管理员权限）或为所有用户安装，可选择创建快捷方式，并可将 `rbu` 添加到 `PATH`。
- **便携版：** 解压并运行 `rbu-gui.exe` 或 `rbu.exe`。
- **更新：** 自动安装会校验 SHA-256，并在标准的 Program Files 目录中使用 GitHub CLI，尝试针对确切的发布工作流和标签进行 GitHub 构建证明验证。若未设置 `RBU_REQUIRE_ATTESTATION=1`，当 CLI 缺失或未通过身份验证时，会跳过证明验证并发出警告。若证明验证失败，或在 `RBU_REQUIRE_ATTESTATION=1` 时 CLI 缺失或未通过身份验证，则会拒绝更新。

> [!WARNING]
> Authenticode 签名是可选的。Windows SmartScreen 可能会对未签名的版本发出警告。校验和可检测文件是否发生变化。请使用下方的证明信息验证来源。

<details>
<summary>维护者发布与签名检查清单</summary>

**维护者。** 在创建新版本标签之前，请等待主分支 CI 运行（包括发布测试）在确切候选提交上通过。请在仓库规则中保护发布标签，防止其被编辑和删除。如果发布失败且提交发生变化，则需要使用新标签。若要生成已签名的发布，请将 `RBU_SIGNING_PFX`（Base64 编码的 PFX）和 `RBU_SIGNING_PASSWORD` 配置为 Actions 机密。设置仓库变量 `RBU_REQUIRE_SIGNATURE=true` 可阻止未签名的发布。仅标签会触发签名。发布程序会再次检查标签，并在发布前比较每个草稿资源的摘要。

</details>

### 验证发布来源

将下载文件的 SHA-256 与 `SHA256SUMS.txt` 中该确切文件名对应的条目进行比较。两者一致即可校验本地副本。若要检查构建来源，请针对预期的仓库、工作流和版本标签验证证明信息。请替换为你所下载的版本和文件名。

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

如果验证失败，请在安装前停止。自动更新程序仅接受本项目的发布渠道。对已安装的卸载程序进行的 Authenticode 检查与发布来源验证是分开的。

### 卸载与清理

- **Inno Setup 安装：** 可在 Windows 设置中卸载 RBU，或使用 `/VERYSILENT /PURGEDATA` 运行卸载程序以执行静默卸载，该操作还会移除已保存的设置、卸载历史、日志、隔离区中的文件和 `.reg` 备份。 此操作仅适用于当前用户配置文件；`%ProgramData%\RBU-Recovery-v1` 下的机器恢复数据不会被删除——请在提权会话中使用 `rbu quarantine purge BATCH_ID --machine --yes` 删除选定的批次。
- 当另一个 RBU 安装已注册，或拥有资源管理器命令或 PATH 标记时，清理会保留共享用户数据。只有更新程序会回收已放弃的更新会话。
- **便携版 / Scoop：** `rbu self-clean --dry-run` 可预览将要移除的内容。运行 `rbu self-clean --cache-only --yes` 可清除 RBU 运行时缓存（`sig-cache.v1`、`sig-cache.v2`、`storage-cache.json`）及原子写入 `.tmp` 文件（`storage-cache.json.tmp`、`gui-state.json.tmp`、`uninstall-history.json.tmp`），或运行 `rbu self-clean --all --yes` 同时移除所有已保存的 RBU 用户数据。 `rbu self-clean --all` 仅删除当前用户的 RBU 数据；`%ProgramData%\RBU-Recovery-v1` 下的机器恢复批次不会被删除——请在提权会话中使用 `rbu quarantine purge BATCH_ID --machine --yes` 明确清除选定的批次。

## 快速开始

### GUI

运行 `rbu-gui.exe`。使用侧边栏搜索、筛选、分组或为应用添加标签，跨搜索选择所有要移除的应用，然后单击 **卸载**（或 **静默卸载** / **强制卸载**）。

使用 `rbu-gui.exe --target-path <path>` 直接打开文件、文件夹或快捷方式，或将其拖放到 `rbu-gui.exe` 上。在 **设置 → 资源管理器集成** 中启用当前用户专用的 **在资源管理器中用 RBU 卸载** 菜单。

| 快捷键 | 操作 |
| --- | --- |
| `Ctrl+F` | 聚焦搜索 |
| `F5` | 重新扫描应用 |
| `Ctrl+A` | 全选可见应用 |
| `Up` / `Down` / `Space` | 导航各行 / 切换复选框（或捕获已待命的 **目标窗口**） |
| `Delete` | 打开所选项目的卸载向导 |
| `Esc` | 取消 **目标窗口** 或关闭当前模态对话框 |

### CLI

普通 `.bcul` 列表最多接受 4,096 个条目。超出限制的导入会整体失败。当名称存在歧义时，请提供准确的已安装 ID。GUI 会从预设选择中排除已保护的应用。

运行 `rbu --help` 或 `rbu <command> --help` 查看完整选项。

```powershell
# List and filter installed apps
rbu list --source winget --filter git

# Filter by drive; optionally include lazy-loaded Windows components and updates
rbu list --drive D:\ --json
rbu list --include-features --include-updates

# Preview an uninstall without making changes
rbu uninstall "winget:Git.Git" --dry-run

# Quiet uninstall with restore point and leftover cleanup
rbu uninstall "winget:Git.Git" --yes --quiet --restore-point --remove-junk good
# Review the dry run before including settings and personal files.
rbu uninstall "winget:Git.Git" --dry-run --remove-junk good --include-app-data

# Register locked leftovers for deletion at next reboot (elevated, requires --remove-junk)
rbu uninstall "winget:Git.Git" --yes --quiet --remove-junk good --delete-on-reboot

# Run a reusable .rbul preset (preview first)
rbu uninstall --preset .\cleanup.rbul --dry-run --json

# Import a read-only .bcul list; --dry-run shows detected Installer Quirks
rbu uninstall --preset .\other-pc.bcul --dry-run

# Maintenance utilities
rbu scan-junk "winget:Git.Git"
rbu dead-registry --dry-run
rbu program-files --remove --dry-run
rbu startup list
rbu quarantine list
rbu quarantine restore <BATCH_ID> --dry-run
rbu quarantine purge <BATCH_ID> --machine --dry-run
rbu self-clean --dry-run
rbu export apps.json
rbu restore-point create --description "before cleanup"
rbu update --check
```

对于便携版更新，当辅助程序启动时，JSON 会报告 `handed_off: true`。在能够确认安装完成之前，CLI 会让 `applied` 保持为 false。随后运行 `rbu update --check --json` 时，若可用，`last_portable_result` 会显示该安装上次记录的结果。

**退出码：** `0` 成功 · `1` 失败/已中止 · `2` 用法错误 · `3` 部分成功 · `4` 需要重启。

<details>
<summary>CLI 技术约定（签名检查、Windows 命令、脚本迁移）</summary>

**签名检查。** GUI 后台检查和 `--verify-signatures` 使用离线 Authenticode 验证，包括 Windows 目录文件。JSON 状态 `valid` 不包含吊销检查；旧状态值 `valid_offline` 会按 `valid` 读取。添加 `--verify-revocation` 可请求 Windows 证书链吊销检查，这可能会联系证书颁发机构。成功的检查会报告 `valid_with_revocation`。`unsigned` 表示未找到签名，而 `unchecked` 表示未获得结论。如果受检查的可执行文件在启动前发生变化，请重新扫描。

**Windows 命令。** RBU 会运行原生 EXE 卸载程序。裸名称仅解析为 System32 或 PATH 中的 EXE。WinGet 和 Chocolatey 需要各自的原生可执行文件。仅有 CMD 或 PowerShell 转发器的 Scoop 安装会被跳过。BAT、CMD、PS1 和 MSI 文件不能直接启动。MSI 移除使用 msiexec.exe。对于受信任的自定义钩子，请明确指定解释器 EXE，并在向导中批准前审查该命令。

**脚本迁移。** 先用 `--dry-run` 试运行，再将其替换为 `--yes`，以授权 `uninstall`、`startup enable/disable/delete`、`dead-registry`、`program-files --remove`、`quarantine restore/purge` 或 `self-clean`。提权还原 HKLM 时，请使用 `rbu quarantine restore BATCH_ID --machine --yes`。缺少确认时，程序会以退出码 2 结束且不弹出提示。两次运行应保持相同模式。CLI 默认使用 `--quiet`，并跳过没有静默命令的应用。使用 `--interactive` 可运行厂商的常规卸载程序。管道和 `--json` 只影响输出。即使在预览期间，跳过也会返回退出码 3。运行前请审查 `plan` 和清理报告。Windows 系统组件需要提升权限，重启时删除残留项同样需要管理员权限。厂商特定要求和实时锁定仍可能改变结果。

</details>

<details>
<summary>审查残留项并还原启动备份</summary>

应用移除后，可使用残留项查找器按应用名称搜索。
取消勾选复选框即可保留特定文件。RBU 会跳过无法完整
列出内容的文件夹。使用 **打开文件夹** 可在资源管理器中检查它们。在命令行中，
`--remove-junk` 会保留应用数据，除非添加 `--include-app-data`。
置信度阈值和共享路径检查仍然适用。

个人文档和存档文件残留项会被标记为需要审查，默认不选中，且除非明确选中否则会被跳过。CLI 的 `scan-junk` 表格会在 `REVIEW` 列中标记它们，并在 `REASON` 列中说明原因。

在移除启动项之前，RBU 会将副本保存到隔离批次中，位置为
`%LOCALAPPDATA%\rbu\quarantine`（在提权会话中移除全机启动项时为
`%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`）。如果保存失败，移除操作会停止。
请妥善保管这些隔离批次，它们可能包含命令行参数和任务定义。

- 可在 GUI 的 **历史记录** 中还原启动备份，或在 CLI 中先运行 `rbu quarantine list`
  查找批次 ID，再运行 `rbu quarantine restore <BATCH_ID> --yes`（建议先加 `--dry-run` 预览）。
- 对于在提权会话中捕获的全机启动项，请以管理员身份运行
  `rbu quarantine restore <BATCH_ID> --machine --yes`（先加 `--dry-run` 预览）。
- 还原操作会将 Run/RunOnce 注册表项恢复到原始视图，并还原计划任务或启动文件夹中的文件/快捷方式，
  不会覆盖现有条目。

</details>

## 从源代码构建

需要 Windows 10/11、Rust 1.92+（MSVC）、Visual Studio 2022 C++ Build Tools + Windows SDK 和 PowerShell。安装包构建会下载 Inno Setup 6.7.1 的便携副本，并在解压前校验固定的 SHA-256。

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

编译和打包时请使用相同的目标。对于 ARM64 架构，请将目标三元组和源目录中的 `x86_64` 都替换为 `aarch64`。若要将发布软件包构建到 `dist\` 中：

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

<details>
<summary>帧测量</summary>

在 Windows 测试配置中分别运行两个 5,000 条目探针。每个探针在预热后记录 12 个无头 egui 帧的中位数。请分别测量每个测试可执行文件的峰值工作集。结果包含布局和形状准备，但不包括 GPU 呈现。

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

实时日志会显示最新的 1,024 条消息。复制日志会导出完整运行记录。

</details>

---
<a id="license"></a>

## 许可证

本项目采用 [MIT](../../LICENSE-MIT) 或 [Apache-2.0](../../LICENSE-APACHE) 双重许可，具体由你选择。
