# OpenIDEA .NET Framework & WebForms

[GitHub 仓库 / Repository](https://github.com/KylinYZ/openidea-netfx-webforms) · [下载 / Releases](https://github.com/KylinYZ/openidea-netfx-webforms/releases)

在 Windows 上使用 OpenIDEA 开发、构建、运行和调试 **.NET Framework 4.5–4.8 ASP.NET WebForms**。项目由 MIT 许可的 `netfxdbg` 调试工具及 `kylinyz.netfx-webforms` 插件组成。

Develop, build, run, and debug **.NET Framework 4.5–4.8 ASP.NET WebForms** on Windows with OpenIDEA. This project combines the MIT-licensed `netfxdbg` debugger with the `kylinyz.netfx-webforms` plugin.

## 功能 / Features

- **安全构建 / Safe build**：默认调用 VS MSBuild 的限定目标，跳过通常会修改 `Web.config` 的 `BeforeBuild`；Full Build 明确执行完整构建。Safe 模式不是不可信 MSBuild 项目的沙箱。 / Default targets bypass the conventional `BeforeBuild` hook that may mutate `Web.config`; Full Build runs the standard build. Safe mode does not sandbox untrusted project tasks.
- **IIS Express**：支持 x86/x64、目录端口模式和 `applicationhost.config` 站点模式，Windows Job Object 管理启动会话及子进程退出。 / Supports x86/x64, directory/port and applicationhost site launches, with Windows Job Object lifetime management.
- **原生 Desktop CLR 调试 / Native Desktop CLR debugging**：MIT 引擎通过 `ICorDebug` 提供 DAP，支持经典 Windows PDB、Shadow Copy 符号回退、断点、条件断点、单步、调用栈和变量。 / MIT DAP engines use `ICorDebug`, classic Windows PDBs and Shadow Copy symbol fallback, with breakpoints, conditions, stepping, stacks and variables.
- **附加 / Attach**：CLI 的 DAP `attach` 支持 `iisexpress.exe`、`w3wp.exe`；默认分离保留进程。当前插件 SDK 的 UI 入口显示 PID 和说明，尚无按 PID 直接附加的宿主接口。 / DAP attach supports IIS Express and IIS worker processes; detach preserves the target by default. The current plugin UI shows PID guidance because its host SDK lacks a direct attach-by-PID API.
- **WebForms 编辑 / Editing**：语法支持、标记/代码隐藏/Designer 切换及 Project View 文件嵌套。 / WebForms syntax, markup/code-behind/designer navigation and Project View file nesting.

## 双模块架构 / Architecture

```text
OpenIDEA v0.1.58+ (plugin API ^1.21)
  └─ plugin/ : kylinyz.netfx-webforms (Rust → wasm32-wasip2)
       └─ process:netfxdbg → debugger/ : .NET 8 CLI / DAP dispatcher
            ├─ VS MSBuild / IIS Express (Windows Job Object)
            ├─ engines/x86/NetFxDbg.Engine.exe → Desktop CLR x86
            └─ engines/x64/NetFxDbg.Engine.exe → Desktop CLR x64
```

| 目录 / Directory | 职责 / Responsibility | 技术 / Stack |
| --- | --- | --- |
| `debugger/` | `netfxdbg` CLI、DAP 分发和 x86/x64 调试引擎 / CLI, DAP dispatcher and engines | C# / .NET 8 / MIT |
| `plugin/` | `kylinyz.netfx-webforms` 编辑、项目树、运行配置 / Editing, project view and run configurations | Rust / `wasm32-wasip2` / OpenIDEA API `^1.21` / MIT |
| `dist/netfxdbg/` | 可复制的完整 Release 工具 / Complete portable Release bundle | framework-dependent |
| `dist/nupkg/` | 本地 Global Tool 安装包 / Local Global Tool package | `netfxdbg.0.2.0.nupkg` |

## 前置条件 / Prerequisites

- Windows x64；Visual Studio 或 Build Tools，包含 MSBuild 和 ASP.NET Web Application targets。 / Windows x64 and Visual Studio or Build Tools with MSBuild and Web Application targets.
- IIS Express x86/x64；项目对应的 .NET Framework 4.5–4.8 targeting packs/reference assemblies。 / Both IIS Express architectures and the targeting packs required by your projects.
- .NET 8 SDK，以及 x86/x64 .NET 8 运行时；**构建本仓库的 `.slnx` 解决方案还需要 .NET 10 SDK**。单独发布/打包 CLI 可用 .NET 8 SDK。 / .NET 8 SDK and both x86/x64 .NET 8 runtimes. **The repository's `.slnx` solution requires .NET 10 SDK**; the CLI project can be published/packed with .NET 8 SDK.
- OpenIDEA v0.1.58+，插件 API `^1.21`。编译插件另需 Rust、`wasm32-wasip2` target 和 `openidea-plugin` CLI。 / OpenIDEA v0.1.58+ with plugin API `^1.21`; plugin development additionally needs Rust, the WASI target and the plugin CLI.

## 本地安装 / Quickstart

以下命令在仓库根目录运行。当前流程从源码生成本地包，**不依赖已发布到 NuGet.org 的 `netfxdbg` 包**。 / Run these commands from the repository root. Installation builds a local package; **it does not assume a published NuGet.org package**.

1. 安装工具 / Install the tools:

   ```powershell
   pwsh -File debugger/scripts/install-local.ps1
   ```

   脚本以 Release、`--self-contained false` 发布，检查两个引擎，清理并更新以下专用目录，再通过 `dotnet tool` 安装本地 0.2.0 包。不会清理 `dist/` 根目录或其中的 `.oiplugin`。可用 `-SkipOpenIdeaTools`、`-SkipGlobalTool` 跳过对应安装目标。 / The installer publishes Release, validates both engines, refreshes only dedicated directories, and installs the local 0.2.0 package through `dotnet tool`. It preserves the `dist/` root and plugin archives. Optional switches skip either installation destination.

   | 位置 / Location | 用途 / Purpose |
   | --- | --- |
   | `dist/netfxdbg/` | Release 发布目录 / Release staging |
   | `%LOCALAPPDATA%\ai.l0ng.openidea\tools\netfxdbg\bin\` | OpenIDEA 完整工具目录 / OpenIDEA bundle |
   | `%USERPROFILE%\.dotnet\tools\netfxdbg.exe` | PATH 上的 Global Tool shim / Global Tool shim on PATH |
   | `%USERPROFILE%\.dotnet\tools\.store\netfxdbg\0.2.0\netfxdbg\0.2.0\tools\net8.0\any\` | CLI 和两个引擎的实际包内容 / Actual CLI and engine payload |

   请确保 `%USERPROFILE%\.dotnet\tools` 在 PATH 中；安装脚本会检查命令是否直接解析到该 shim。OpenIDEA 已启动时，更新 PATH 后须重启。 / Ensure the tools directory is on PATH. The installer checks shim resolution. Restart OpenIDEA after changing PATH.

2. 安装插件 / Install the plugin:

   ```powershell
   openidea-plugin link ./plugin
   ```

   或在 OpenIDEA Plugins UI 安装已打包的 `dist/kylinyz.netfx-webforms-0.1.0.oiplugin`。开发链接需要先构建插件，见下文。 / Alternatively, install the packed archive through OpenIDEA Plugins UI. Build the plugin before linking a development checkout.

3. 批准唯一的进程执行权限 `process:netfxdbg`，运行 **WebForms: Scan & Add IIS Express Configurations**，检查站点路径后点击 **Run** 或 **Debug**。插件还声明基础权限 `project.read`、`storage`、`events`，可选权限见下文。 / Approve the sole process execution permission, run the scan command, review site paths, and choose Run or Debug. Base capabilities are also declared as described below.

## CLI 参考 / CLI reference

| 命令 / Command | 用途 / Purpose |
| --- | --- |
| `netfxdbg --version` | 输出 `netfxdbg 0.2.0` / Print version |
| `netfxdbg --interpreter=vscode` | 启动 stdio DAP；使用 Content-Length 消息帧 / Start framed stdio DAP |
| `netfxdbg env --json` | 枚举 `msbuilds`、`iisExpress.{x86,x64}`、`frameworks` / Discover installed tools |
| `netfxdbg build --project C:\Projects\Web\Web.csproj --mode safe --config Debug` | 默认安全目标构建；完整构建用 `--mode full` / Safe targets; opt into full build explicitly |
| `netfxdbg run --bitness x64 --path C:\Projects\Web --port 8080 --clr v4.0` | 启动目录站点；Ctrl+C 停止 / Run a directory site; stop with Ctrl+C |
| `netfxdbg run --bitness x86 --config C:\Projects\Web\.vs\config\applicationhost.config --site Web --clr v4.0` | 按配置和站点运行 / Run a configured site |
| `netfxdbg ps --json` | 输出可访问的候选进程 JSON 数组 / List accessible candidate processes |
| `netfxdbg inspect-app-host --project-root C:\Projects\Web` | 只读扫描 `.vs` 站点、绑定和物理路径 / Read-only site, binding and path discovery |

DAP 可传 `launch` 或 `attach`（`processId`），引擎按实际目标架构选择。API、消息约定及完整测试矩阵见 [debugger/README.md](debugger/README.md)。 / DAP supports launch and attach with architecture selection; see the debugger documentation for contracts and test coverage.

## 安全与权限 / Security and permissions

插件不执行任意 shell 命令，仅通过受限的 `process:netfxdbg` 启动工具。CLI 使用参数列表启动已发现且经过路径白名单校验的 MSBuild、IIS Express 等工具，校验项目边界并拒绝路径链接越界。项目构建、运行和调试本身会执行项目代码，须只打开可信项目；Full Build 可执行 `BeforeBuild`。 / The plugin has no arbitrary shell execution capability. The CLI uses argument-list process launches, tool path allowlists and project boundary checks. Building, running or debugging executes project code: use trusted projects. Full Build may run `BeforeBuild`.

最小必需能力是 `project.read`、`storage`、`events`、`process:netfxdbg`；`editor.read`、`net:127.0.0.1`、`net:localhost` 为可选能力，用于编辑器上下文和本地站点探测。产品发布依赖均为 MIT；测试专用 xUnit 的 Apache-2.0 依赖不随产品发布。详见 [THIRD-PARTY.md](debugger/THIRD-PARTY.md)。 / Required capabilities cover workspace reads, preferences, events and the single tool process. Optional capabilities support editor context and local readiness checks. Shipping dependencies are MIT; Apache-2.0 xUnit components remain test-only.

## 构建和测试 / Building and testing

仓库根目录执行；测试会构建专用 fixture 并启动、停止测试 IIS Express，勿用于生产站点验收。 / Run from the root. Tests build fixtures and manage test IIS Express processes.

```powershell
$ErrorActionPreference = 'Stop'
dotnet build debugger/NetFxDbg.slnx
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
dotnet test debugger/NetFxDbg.slnx --no-build
if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
```

也可直接 `dotnet test debugger/NetFxDbg.slnx`。测试覆盖 .NET Framework 4.5/4.8 × x86/x64、真实 DAP、HTTP 和附加调试。 / A single `dotnet test` also builds first. Coverage includes the four framework/architecture combinations, DAP, HTTP and attach.

插件开发者在 `plugin/` 目录执行以下连续步骤。这些步骤会写入插件构建目录。 / Plugin developers run the following sequence inside `plugin/`; these commands write build artifacts.

```powershell
$ErrorActionPreference = 'Stop'
cargo test
if ($LASTEXITCODE -ne 0) { throw 'Rust tests failed' }
openidea-plugin build
if ($LASTEXITCODE -ne 0) { throw 'Plugin build failed' }
openidea-plugin check
if ($LASTEXITCODE -ne 0) { throw 'Plugin validation failed' }
openidea-plugin pack
if ($LASTEXITCODE -ne 0) { throw 'Plugin packaging failed' }
```

## Marketplace 发布 / Community Marketplace submission

社区市场仓库：[l0ng-ai/openidea-plugins](https://github.com/l0ng-ai/openidea-plugins)。遵循其当前贡献说明提交插件条目；本地打包不等于已提交或已获市场收录。 / Follow the marketplace repository's current contribution instructions. Local packaging does not imply submission or acceptance.

1. 执行上述测试、`openidea-plugin check` 和 `openidea-plugin pack`，确认清单版本、API 兼容范围及权限理由准确。 / Validate tests, manifest compatibility, versions and capability reasons.
2. 将完整的 `dist/netfxdbg/` 目录打成 Release ZIP，保留 `engines/x86/`、`engines/x64/`；与 `.oiplugin`、可选本地 `.nupkg` 一并上传到项目 GitHub Release。不要只上传 CLI EXE。 / Publish a ZIP of the complete CLI bundle, the plugin archive and optionally the local tool package to your project's GitHub Release.
3. 在仓库根目录核对上传前 SHA-256，并将实际下载 URL、版本和校验和按市场当前格式提交 PR。 / Calculate SHA-256 and submit actual download URLs, versions and checksums using the marketplace's current format.

   ```powershell
   Get-FileHash -Algorithm SHA256 -LiteralPath ./dist/kylinyz.netfx-webforms-0.1.0.oiplugin
   Get-FileHash -Algorithm SHA256 -LiteralPath ./dist/nupkg/netfxdbg.0.2.0.nupkg
   # Also hash the final CLI ZIP using its actual release filename.
   ```

## 已知限制 / Known limitations

- 仅 Windows；目标为 Desktop CLR，非现代 .NET 应用调试器。 / Windows only; targets Desktop CLR applications.
- 附加 `w3wp.exe` 需要 Administrator 权限，并须匹配目标位数。 / Attaching to IIS worker processes requires Administrator privileges and matching architecture.
- 不支持 Edit & Continue；需要可匹配的经典 Windows PDB。 / No Edit & Continue; matching classic Windows PDBs are required.
- 优先在 `.aspx.cs` 代码隐藏中打断点，内联 `.aspx` 的 `<% ... %>` 受生成代码和符号映射限制。 / Prefer code-behind breakpoints; inline ASPX mappings depend on generated code and symbols.
- 工具安装、CLI 检查和自动测试不能替代 OpenIDEA 中的权限确认、Run/Debug UI 及具体业务项目验收。 / Installation and automated checks do not replace OpenIDEA UI and application acceptance testing.

## 许可 / License

[MIT License](LICENSE) · Copyright (c) 2026 kylinyz
