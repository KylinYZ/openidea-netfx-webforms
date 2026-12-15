# OpenIDEA .NET Framework & WebForms

[GitHub 仓库 / Repository](https://github.com/KylinYZ/openidea-netfx-webforms) · [下载 / Releases](https://github.com/KylinYZ/openidea-netfx-webforms/releases)

在 Windows 上使用 OpenIDEA 开发、构建、运行和调试 **.NET Framework 4.5–4.8 ASP.NET WebForms**。项目由 MIT 许可的 `netfxdbg` 调试工具及 `kylinyz.netfx-webforms` 插件组成。

Develop, build, run, and debug **.NET Framework 4.5–4.8 ASP.NET WebForms** on Windows with OpenIDEA. This project combines the MIT-licensed `netfxdbg` debugger with the `kylinyz.netfx-webforms` plugin.

当前版本为插件 `0.3.4` 与调试工具 `netfxdbg 0.4.2`。 / Current versions are plugin `0.3.4` and `netfxdbg 0.4.2`.

## 功能 / Features

- **解决方案 / Solutions**：在原版 OpenIDEA 打开受信任的文件夹，项目树展示目录时，插件自动发现 `.sln`、`.slnx` 或 `.csproj` 并打开解决方案资源管理器。面板会记住上次选择，也可以从其工具栏切换。 / When the project tree displays a trusted folder in stock OpenIDEA, the plugin discovers `.sln`, `.slnx`, or `.csproj` files and opens Solution Explorer. Use its toolbar to switch entries.
- **构建 / Build**：支持项目和解决方案构建、清理、重新生成。Safe Build 默认跳过 `BeforeBuild`，Full Build 执行标准构建。构建输出可实时查看，MSBuild 错误和警告可在 Problems 面板定位。 / Build projects or solutions, clean, and rebuild. Safe Build bypasses `BeforeBuild` by default. Full Build runs the standard targets. The plugin streams output and publishes MSBuild diagnostics to Problems.
- **项目脚手架 / Scaffolding**：从项目树创建 `.aspx`、`.ascx` 或 `.ashx` 及配套文件，登记到传统 `.csproj`。需要可选的 `project.write` 权限。 / Create Web Forms, user controls, and generic handlers with their companion files and legacy `.csproj` entries. Requires the optional `project.write` permission.
- **IIS Express**：支持 x86/x64、目录端口模式和 `applicationhost.config` 站点模式，Windows Job Object 管理启动会话及子进程退出。 / Supports x86/x64, directory/port and applicationhost site launches, with Windows Job Object lifetime management.
- **原生 Desktop CLR 调试 / Native Desktop CLR debugging**：MIT 引擎通过 `ICorDebug` 提供 DAP，支持经典 Windows PDB、Shadow Copy 符号回退、断点、条件断点、单步、调用栈和变量。 / MIT DAP engines use `ICorDebug`, classic Windows PDBs and Shadow Copy symbol fallback, with breakpoints, conditions, stepping, stacks and variables.
- **变量和表达式 / Variables and expressions**：可展开 `DataTable`、`DataRow`、`DataSet`、列表、字典、`Hashtable` 与 `NameValueCollection`，并通过 `Raw View` 查看底层字段。监视与条件断点支持属性、索引器、`ToString()` 和常用运算符，目标代码求值达到 2 秒后请求中止。 / Expand common collections and ADO.NET types with a Raw View for backing fields. Watches and conditional breakpoints support properties, indexers, `ToString()`, and common operators. The debugger requests an abort after a two-second target evaluation budget.
- **附加 / Attach**：从 WebForms 面板按 PID 附加 `iisexpress.exe` 或 `w3wp.exe`，进程列表显示可用的应用池和管理员权限提示。默认分离保留进程。 / Attach by PID from the WebForms panel. The process list shows app pool and elevation information when available. Detach preserves the target by default.
- **内联断点与异常 / Inline breakpoints and exceptions**：支持 `.aspx` 内联代码断点、首次抛出与用户代码未处理两种异常筛选、`exceptionInfo` 和 Just My Code。 / Supports inline ASPX breakpoints, first-chance and user-unhandled exception filters, `exceptionInfo`, and Just My Code.
- **WebForms 编辑 / Editing**：指令、服务器控件及事件处理方法补全，事件方法与关联文件路径跳转，实时 `WF001`–`WF005` 静态诊断，标记/代码隐藏/Designer 切换及 Project View 文件嵌套。 / Directive, server-control and event-handler completions, handler/path definitions, live `WF001`–`WF005` diagnostics, companion navigation and file nesting.
- **环境体检 / Environment health**：按项目目标核对 Framework 引用程序集、Web targets、IIS Express 位数、Roslyn `BuildHost-net472` 和 .NET SDK，并检查 `netfxdbg >= 0.4.0`。 / Check targeting packs, Web targets, IIS Express architecture, Roslyn BuildHost, installed SDKs and the minimum debugger version.
- **调试边界兼容 / Debugger refinements**：DataRow 列名按精确匹配和表的大小写规则求值，支持 `DateTime`、`Guid` 及自定义 struct 的方法和属性求值。附加列表优先显示 IIS Express 与 IIS 工作进程，附加配置按 .NET 工作区过滤。 / Case-aware DataRow lookup, struct method/property evaluation, IIS process priority and .NET workspace attach filtering.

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
| `dist/nupkg/` | 本地 Global Tool 安装包 / Local Global Tool package | `netfxdbg.<version>.nupkg` |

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

   脚本以 Release、`--self-contained false` 发布，检查两个引擎，更新专用目录，再通过 `dotnet tool` 安装清单中的本地版本。可用 `-SkipOpenIdeaTools`、`-SkipGlobalTool` 跳过对应安装目标。 / The installer publishes Release, validates both engines, refreshes the dedicated directories, and installs the manifest-defined local package through `dotnet tool`. Optional switches skip either installation destination.

   | 位置 / Location | 用途 / Purpose |
   | --- | --- |
   | `dist/netfxdbg/` | Release 发布目录 / Release staging |
   | `%LOCALAPPDATA%\ai.l0ng.openidea\tools\netfxdbg\bin\` | OpenIDEA 完整工具目录 / OpenIDEA bundle |
   | `%USERPROFILE%\.dotnet\tools\netfxdbg.exe` | PATH 上的 Global Tool shim / Global Tool shim on PATH |
   | `%USERPROFILE%\.dotnet\tools\.store\netfxdbg\<version>\netfxdbg\<version>\tools\net8.0\any\` | CLI 和两个引擎的实际包内容 / Actual CLI and engine payload |

   请确保 `%USERPROFILE%\.dotnet\tools` 在 PATH 中；安装脚本会检查命令是否直接解析到该 shim。OpenIDEA 已启动时，更新 PATH 后须重启。 / Ensure the tools directory is on PATH. The installer checks shim resolution. Restart OpenIDEA after changing PATH.

2. 安装插件 / Install the plugin:

   ```powershell
   openidea-plugin link ./plugin
   ```

   或在 OpenIDEA Plugins UI 安装与 `plugin.toml` 版本一致的 `dist/<plugin-id>-<version>.oiplugin`。开发链接需要先构建插件，见下文。更新已链接的插件后，点击 **从磁盘重新加载**。 / Alternatively, install the packed archive whose name matches `plugin.toml` through OpenIDEA Plugins UI. Build the plugin before linking a development checkout. Reload a linked plugin from disk after updating it.

3. 批准 `process:netfxdbg`，在 WebForms 面板点 **扫描工作区 → 编辑运行配置**。新增或选中 **ASP.NET Web Forms（IIS Express）** 配置，选择 Web 项目，填写端口并保存，再点击 **运行** 或 **调试**。 / Approve `process:netfxdbg`, then scan the workspace and open **Edit Run Configurations** from the WebForms panel. Add or select an **ASP.NET Web Forms (IIS Express)** configuration, select the project, enter a port, and save before running or debugging. [中文验收手册](docs/TESTING-zh-CN.md)

### 资源管理器菜单 / Explorer menu

在仓库根目录执行第一条命令，为当前用户添加 `.sln` 文件的 **Open Solution in OpenIDEA** 右键菜单。脚本自动查找 `openidea.exe`，也可通过 `-OpenIdeaPath` 指定。菜单采用当前用户的注册表项，无需管理员权限。第二条命令移除菜单和辅助脚本。 / Run the first command from the repository root to register the per-user Explorer menu for `.sln` files. Use `-OpenIdeaPath` to supply the executable explicitly. Run the second command to remove the menu and its helper.

```powershell
pwsh -File ./scripts/register-sln-menu.ps1
```

```powershell
pwsh -File ./scripts/register-sln-menu.ps1 -Uninstall
```

## CLI 参考 / CLI reference

| 命令 / Command | 用途 / Purpose |
| --- | --- |
| `netfxdbg --version` | 输出清单中的版本 / Print the manifest-defined version |
| `netfxdbg --interpreter=vscode` | 启动 stdio DAP；使用 Content-Length 消息帧 / Start framed stdio DAP |
| `netfxdbg env --json` | 枚举 `msbuilds`、`iisExpress.{x86,x64}`、`frameworks` 和 Roslyn 探测结果 / Discover installed tools and Roslyn components |
| `netfxdbg build --project C:\Projects\Web\Web.csproj --mode safe --config Debug` | 支持 `.csproj` 或 `.sln`，模式为 `safe`、`full`、`clean`、`rebuild` / Accepts `.csproj` or `.sln` with safe, full, clean, and rebuild modes |
| `netfxdbg run --bitness x64 --path C:\Projects\Web --port 8080 --clr v4.0` | 启动目录站点；Ctrl+C 停止 / Run a directory site; stop with Ctrl+C |
| `netfxdbg run --bitness x86 --config C:\Projects\Web\.vs\config\applicationhost.config --site Web --clr v4.0` | 按配置和站点运行 / Run a configured site |
| `netfxdbg ps --json` | 输出候选进程，包含 `appPool` 和 `isElevatedRequired` / List candidate processes with app pool and elevation fields |
| `netfxdbg inspect-app-host --project-root C:\Projects\Web` | 只读扫描 `.vs` 站点、绑定和物理路径 / Read-only site, binding and path discovery |

DAP 支持 `attach`（`processId`）和插件使用的 `launch`（`program: "netfxdbg"`、`args: ["attach", "--pid", "<PID>"]`）。引擎按实际目标架构选择。 / DAP supports both a direct attach request and the plugin's launch wrapper, with engine selection by target architecture. [调试器协议及测试 / Debugger contracts and tests](debugger/README.md)

## 安全与权限 / Security and permissions

插件不执行任意 shell 命令，仅通过受限的 `process:netfxdbg` 启动工具。CLI 使用参数列表启动已发现且经过路径白名单校验的 MSBuild、IIS Express 等工具，校验项目边界并拒绝路径链接越界。项目构建、运行和调试本身会执行项目代码，须只打开可信项目；Full Build 可执行 `BeforeBuild`。 / The plugin has no arbitrary shell execution capability. The CLI uses argument-list process launches, tool path allowlists and project boundary checks. Building, running or debugging executes project code: use trusted projects. Full Build may run `BeforeBuild`.

`process:netfxdbg` 用于查找构建工具、执行 MSBuild、启动 IIS Express 和调试 .NET Framework。其他必需权限 `project.read`、`storage` 和 `events` 用于读取工作区、保存首选项和同步项目状态。 / `process:netfxdbg` discovers build tools, runs MSBuild, starts IIS Express, and debugs .NET Framework. The other required capabilities, `project.read`, `storage`, and `events`, support workspace reads, preferences, and project updates.

可选权限 `net:127.0.0.1` 和 `net:localhost` 用于本机端口和 IIS Express 站点就绪检查。`editor.read` 用于配套文件导航，`project.write` 用于 **新建 WebForms 项** 及其 `.csproj` 登记。 / Optional `net:127.0.0.1` and `net:localhost` check local ports and IIS Express readiness. `editor.read` supports companion-file navigation. `project.write` supports the New WebForms Item wizard and its `.csproj` updates. [第三方依赖 / Third-party dependencies](debugger/THIRD-PARTY.md)

## 构建和测试 / Building and testing

仓库根目录执行；测试会构建专用 fixture 并启动、停止测试 IIS Express，勿用于生产站点验收。 / Run from the root. Tests build fixtures and manage test IIS Express processes.

```powershell
$ErrorActionPreference = 'Stop'
dotnet build debugger/NetFxDbg.slnx --nologo -warnaserror
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
dotnet test debugger/NetFxDbg.slnx --no-build
if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
```

也可直接 `dotnet test debugger/NetFxDbg.slnx`。测试覆盖 .NET Framework 4.5/4.8 × x86/x64、真实 DAP、HTTP 和附加调试。 / A single `dotnet test` also builds first. Coverage includes the four framework/architecture combinations, DAP, HTTP and attach.

在仓库根目录执行以下步骤以生成插件包。构建脚本会映射 WASM 中的本地构建路径。 / Run from the repository root to build and validate the plugin archive. The build script remaps local build paths in the WASM.

```powershell
$ErrorActionPreference = 'Stop'
cargo test --manifest-path plugin/Cargo.toml
if ($LASTEXITCODE -ne 0) { throw 'Rust tests failed' }
./plugin/scripts/build.ps1
openidea-plugin check ./plugin
if ($LASTEXITCODE -ne 0) { throw 'Plugin validation failed' }
New-Item -ItemType Directory -Path ./dist -Force | Out-Null
$manifest = Get-Content -LiteralPath ./plugin/plugin.toml -Raw
$pluginId = [regex]::Match($manifest, '(?m)^id\s*=\s*"([^"]+)"').Groups[1].Value
$pluginVersion = [regex]::Match($manifest, '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
if (-not $pluginId -or -not $pluginVersion) { throw 'Unable to read plugin id/version' }
$archive = "./dist/$pluginId-$pluginVersion.oiplugin"
openidea-plugin pack ./plugin --out $archive
if ($LASTEXITCODE -ne 0) { throw 'Plugin packaging failed' }
openidea-plugin check $archive
if ($LASTEXITCODE -ne 0) { throw 'Packed plugin validation failed' }
```

## Marketplace 发布 / Community Marketplace submission

社区市场仓库：[l0ng-ai/openidea-plugins](https://github.com/l0ng-ai/openidea-plugins)。遵循其当前贡献说明提交插件条目；本地打包不等于已提交或已获市场收录。 / Follow the marketplace repository's current contribution instructions. Local packaging does not imply submission or acceptance.

完整流程、签名密钥保管、Tag 发布、市场 PR 和可选 NuGet 发布见 [docs/PUBLISHING.md](docs/PUBLISHING.md)。 / See [docs/PUBLISHING.md](docs/PUBLISHING.md) for key management, tag publication, marketplace PRs and optional NuGet publishing.

Release 工作流动态解析清单版本，可选用 `OPENIDEA_SIGNING_KEY` 签名，并自动生成市场登记草稿与 `SHA256SUMS.txt`。未配置签名 Secret 时会回退为无签名打包。 / The release workflow resolves manifest versions, optionally signs with `OPENIDEA_SIGNING_KEY`, and generates a marketplace draft and checksums. Without the signing secret it falls back to an unsigned archive.

## 已知限制 / Known limitations

- 仅 Windows；目标为 Desktop CLR，非现代 .NET 应用调试器。 / Windows only; targets Desktop CLR applications.
- 附加 `w3wp.exe` 需要 Administrator 权限，并须匹配目标位数。 / Attaching to IIS worker processes requires Administrator privileges and matching architecture.
- 不支持 Edit & Continue；需要可匹配的经典 Windows PDB。 / No Edit & Continue; matching classic Windows PDBs are required.
- `.aspx` 内联断点依赖生成的程序集和匹配符号。 / Inline ASPX breakpoints require the generated assemblies and matching symbols.
- Hover 只读取字段和支持的集合数据。监视和条件断点可以执行目标代码，原生调用的中止恢复受 CLR 安全点限制。 / Hover reads fields and supported collection data. Watches and conditions can execute target code, and abort recovery for native calls depends on CLR safe points.
- 新建项会检查同名文件，并在失败重试时核对已生成内容。SDK 的文件检查和写入分两步执行，避免与其他进程同时写入同一目录和项目文件。 / The wizard checks for existing files and verifies generated content when retrying. The SDK checks and writes separately, so avoid concurrent writes to the target files and project file.

## 许可 / License

[MIT License](LICENSE) · Copyright (c) 2026 kylinyz
