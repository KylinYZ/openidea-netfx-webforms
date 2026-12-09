# netfxdbg

Windows 上的 Desktop CLR v4.0.30319 调试器。Core、Engine、Cli、Tests 均为 `net8.0`；CLI 通过 DAP stdio 分发到匹配目标位数的 ClrDebug 引擎，支持 IIS Express WebForms 与托管 EXE 的启动及附加调试。

源码与问题反馈：[KylinYZ/openidea-netfx-webforms](https://github.com/KylinYZ/openidea-netfx-webforms)。

## 构建与测试

需要 .NET 10 SDK 读取 `NetFxDbg.slnx`，运行时使用 .NET 8；需要安装带 WebApplications targets 的 Visual Studio MSBuild、IIS Express x86/x64，以及 .NET Framework 4.5/4.8 reference assemblies。

在仓库根目录可单独执行：

```powershell
$ErrorActionPreference = 'Stop'
cd debugger
dotnet build NetFxDbg.slnx
if ($LASTEXITCODE -ne 0) { throw 'dotnet build failed' }
dotnet test NetFxDbg.slnx
if ($LASTEXITCODE -ne 0) { throw 'dotnet test failed' }
```

解决方案只包含四个 SDK 项目。两个传统 WebForms 项目不加入解决方案，由测试通过真实 VS MSBuild 单独构建。测试串行运行，构建时自动优先选择有 WebApplications targets 的 VS 安装；会真实启动并终止测试专用 IIS Express，验证 HTTP 响应，不操作其他 IIS Express 进程。

NuGet 使用标准全局包缓存，无需设置 `DOTNET_CLI_HOME` 或 `NUGET_PACKAGES`，也不创建仓库本地 `.dotnet` / `.packages`。构建 CLI 自动执行两次 framework-dependent publish，产物位于：

- `src/NetFxDbg.Cli/bin/Debug/net8.0/netfxdbg.exe`
- `src/NetFxDbg.Cli/bin/Debug/net8.0/engines/x86/NetFxDbg.Engine.exe`
- `src/NetFxDbg.Cli/bin/Debug/net8.0/engines/x64/NetFxDbg.Engine.exe`

部署时复制整个 CLI 输出目录；目标机需要 x86 和 x64 的 .NET 8 运行时及匹配位数的 Desktop CLR/IIS Express。仅开发中需要跳过引擎发布时可使用 `-p:SkipStageEngines=true`。

## Release 安装与 Global Tool

在仓库根目录执行 `pwsh -File debugger/scripts/install-local.ps1`，或在本目录执行 `pwsh -File scripts/install-local.ps1`。脚本以 Release 发布到 `dist/netfxdbg/`，更新 `%LOCALAPPDATA%\ai.l0ng.openidea\tools\netfxdbg\bin\`，并将 `dist/nupkg/netfxdbg.<版本>.nupkg` 通过 `dotnet tool` 安装到 `%USERPROFILE%\.dotnet\tools\`。包版本从 CLI 项目的 `Version` 读取。支持 `-SkipOpenIdeaTools` 和 `-SkipGlobalTool`；清理仅针对专用暂存及安装目录，不删除 `dist/` 根目录的插件包。

`dotnet publish -c Release` 和 `dotnet pack -c Release` 会将两个架构引擎分别放入发布目录的 `engines/x86/`、`engines/x64/`。Global Tool 包内对应 `tools/net8.0/any/engines/`；安装后 CLI 通过 `.store` 中的 `AppContext.BaseDirectory` 找到引擎。不要把 DLL 散放在 `.dotnet/tools/`，也不要手工创建 shim。本地安装不依赖 NuGet.org 上已发布的同名包。

验证时检查 `Get-Command netfxdbg`、`netfxdbg --version`、`netfxdbg env --json` 和 `netfxdbg ps --json`。发布包和 OpenIDEA 工具目录中的 EXE 也支持相同命令。完整安装、权限及市场交付说明见[根目录 README](../README.md)。

### 使用已安装 Release CLI 验收

先完成上述构建及安装。在仓库根目录可单独执行以下命令，`NETFXDBG_TEST_CLI` 将真实 DAP 测试切换到 PATH 中的已安装 EXE。该组覆盖 x86/x64 IIS Express 的启动和附加、DataRow 列名匹配、DateTime/Guid/自定义 struct 与装箱接收者求值、重复求值和超时恢复，并继续验证目标 HTTP 请求成功。测试通过 Job 对象清理本次创建的进程。

```powershell
$ErrorActionPreference = 'Stop'
$cli = (Get-Command netfxdbg -CommandType Application -ErrorAction Stop).Source
$previousCli = $env:NETFXDBG_TEST_CLI
try {
    $version = & $cli --version
    $expectedVersion = ([xml](Get-Content -LiteralPath 'debugger/src/NetFxDbg.Cli/NetFxDbg.Cli.csproj' -Raw)).Project.PropertyGroup.Version
    if ($LASTEXITCODE -ne 0 -or "$version".Trim() -ne "netfxdbg $expectedVersion") { throw 'Installed CLI version mismatch' }
    & $cli env --json
    if ($LASTEXITCODE -ne 0) { throw 'Installed environment discovery failed' }
    & $cli ps --json
    if ($LASTEXITCODE -ne 0) { throw 'Installed process discovery failed' }
    $env:NETFXDBG_TEST_CLI = $cli
    dotnet test debugger/NetFxDbg.slnx --no-build --filter 'FullyQualifiedName~V03PartBTests'
    if ($LASTEXITCODE -ne 0) { throw 'Installed Release DAP acceptance failed' }
    $remaining = @(Get-Process iisexpress -ErrorAction SilentlyContinue)
    if ($remaining.Count -ne 0) { throw 'IIS Express processes remain; inspect their ownership before cleanup' }
} finally {
    $env:NETFXDBG_TEST_CLI = $previousCli
}
```

`env --json` 在原有字段后增加 `roslyn`，包含 `serverPath`、`buildHostNet472Path`、`buildHostNet472Found` 和 `dotnetSdks`。Roslyn 与 SDK 探测读取 OpenIDEA 工具目录、用户的 `.dotnet/tools` 和 64 位 Program Files 下的 `dotnet/sdk`，缺失路径返回 `null`、`false` 或空数组。`ps --json` 按 IIS Express、w3wp、其他 Desktop CLR 进程的优先级排序，同组按站点名或进程名、进程名和 PID 排序。

## CLI 与 DAP

`netfxdbg --help` 列出 `env --json`、`ps --json`、`inspect-app-host --project-root`、`build`、`run` 及 `--interpreter=vscode`。DAP 通道只写带 Content-Length 的 UTF-8 JSON；目标 stdout/stderr 通过 output 事件转发。

OpenIDEA 启动约定示例：

```json
{
  "program": "netfxdbg",
  "args": ["run", "--bitness", "x64", "--path", "C:\\Projects\\openidea-netfx-webforms\\debugger\\tests\\FixtureWebForms48", "--port", "17848", "--clr", "v4.0"],
  "cwd": "C:\\Projects\\openidea-netfx-webforms\\debugger\\tests\\FixtureWebForms48"
}
```

也支持 `--config <applicationhost.config> --site <name>`，自动从站点物理目录推导 `bin` 符号搜索路径；直接指定已验证的 IIS Express 或托管 EXE 同样可用。AnyCPU 默认选 x64，Prefer32Bit 选 x86；显式 `bitness` 必须匹配目标的实际启动架构。附加使用 `processId`，可同时提供 `cwd` 和 `symbolSearchPaths`。

CLI `run` 与 DAP wrapper 的目录模式、AppHost 模式均接受 `--clr v4.0`。`program` 可以是 `netfxdbg` / `netfxdbg.exe` 或其完整路径（包括无 `.exe` 后缀）；省略、空串或纯空白的 `cwd` 均使用当前目录。Stop 可直接发送 `disconnect` 和 `terminateDebuggee: true`，也可先发送 `terminate` 再发送 `disconnect`；适配器会分别应答，直到 disconnect 才关闭通道。

支持启动前延迟断点、运行中替换/清除断点、条件和命中次数（整数、比较或 `% N`）、托管线程、调用栈、局部变量、参数、字符串、数组前 100 项、对象及继承字段、自动属性 backing field 名称整理，以及 `next` / `stepIn` / `stepOut` / `pause` / `continue`。

`DataTable`、`DataRow`、`DataSet`、`List<T>`、ArrayList/IList、Collection/ReadOnlyCollection、`Dictionary<K,V>`、`Hashtable` 和 `NameValueCollection` 使用字段读取提供摘要、逻辑节点及 `Raw View`。展开最多显示 100 项，列表与数组下标可直接访问显示范围外的元素。DataRow 字符串列索引优先精确匹配；按本插件约定，`CaseSensitive=false` 时允许唯一的忽略大小写匹配，多个候选则报告歧义，`CaseSensitive=true` 时要求精确匹配。字典、Hashtable 和名称集合索引访问调用目标的真实索引器，遵循集合配置的比较器、缺失键和索引重载语义。Hover 对这些集合索引明确报告不支持，避免执行目标中的比较器或索引器代码。表格按实际行顺序读取当前或正在编辑的记录，保留 `DBNull`、空串和零的差异。

表达式与条件断点支持字段、属性、整数或字符串索引器、`ToString()`、括号、字面量以及 `== != < <= > >= && || ! + - * / % ?. ??`。布尔和空值运算遵循短路规则。Hover 仅使用字段和已支持类型的只读展开，watch/repl 与条件断点可执行 Getter、索引器及 `ToString()`，这些调用会运行目标代码并可能改变目标状态。

值类型接收者由 CLR 的函数求值接口直接传入，支持 DateTime、自定义 struct 的只读属性和 DateTime/Guid/struct 的 `ToString()`。引用类型与装箱对象使用强句柄保持存活。

函数求值限定于安全托管暂停点，执行预算为 2,000ms。到期即请求 `Abort()`，随后至多使用 200ms 清理预算并尝试 `RudeAbort()`。原生调用暂时无法中止时，错误响应明确报告中止仍在等待，保持目标暂停并保存恢复状态。后续求值、继续或附加分离会先完成中止恢复，恢复后再执行操作。迟到的 EvalComplete/EvalException 通过 output 事件报告，额外 Stop 计数会被配对释放。调试线程状态恢复失败时保存原值并明确报错，后续操作再次尝试恢复。永久阻塞的原生调用需返回后才能恢复继续或分离。

函数求值会使旧变量引用失效，应重新请求 scopes 或 evaluate。客户端声明 `supportsInvalidatedEvent` 时会收到 variables 失效事件，栈帧 ID 在当前暂停期间按线程及栈深度重新解析。

配置完成前引擎保留初始 CLR 停止状态；每个新 AppDomain 会先 Attach，模块加载时关闭 JIT 优化并绑定断点。启动会话使用嵌套 kill-on-close Job；附加会话默认 disconnect 清除断点并分离，保留目标，显式 `terminateDebuggee: true` 才终止目标。

## Core API

- `EnvironmentDiscovery.Discover()` / `SelectBestMsBuild()`：环境枚举及 Web targets 优先排序，支持非系统盘 VS 安装。
- `SecurityValidator`：校验已安装的 MSBuild、vswhere、IIS Express、项目路径和根目录边界；拒绝路径上的 reparse points。
- `MsBuildRunner.BuildAsync()`：参数列表启动，stdout/stderr 回调及捕获，支持取消。`Safe` 只执行 ResolveReferences、CoreCompile、CopyFilesToOutputDirectory；`Full` 执行 Build。
- `JobObjectProcessHost.Launch()` / `AssignProcess()` / `Kill()` / `Dispose()`：进程加入具有 kill-on-close 的 Windows Job，关闭时显式终止 Job 中的进程树。返回的 `Process` 由调用方释放；调用方也必须释放 host。
- `PeBitnessInspector`：PE/CLI flags 检查与运行中 PID 位数检测。AnyCPU 的 `Bitness` 表示 PE machine（x86），实际运行选择另由 `IsAnyCpu`、`Prefers32Bit` 表达。
- `ProcessDiscovery.List()`：IIS Express、w3wp 及可访问的 Desktop CLR 进程；通过原生 NtQueryInformationProcess 读取命令行，访问失败时为 null。
- `AppHostInspector.Inspect()`：只扫描项目 `.vs`，解析 config/sites/bindings/applications，拒绝 DTD 和目录链接越界。
- `SymbolProvider`：纯托管 dnlib PDB reader；按同目录、RSDS 原始路径、搜索目录依次找 PDB；DLL/PDB 全部读入内存。`Find()` 根据源码行找断点，`Resolve()` 根据 method token/IL offset 反查，`GetLocals()` / `GetParameters()` 返回作用域与变量名。

`Safe` 是限制默认 MSBuild 目标的构建模式，不是任意项目文件的沙箱；MSBuild 项目本身仍能声明自定义任务和 BeforeTargets/AfterTargets，使用前必须信任项目内容。

### inspect-app-host JSON

`netfxdbg inspect-app-host --project-root <dir>` 同时输出 `projectRoot`、`configPath`、`sites` 和 `configs`。`configPath` 是首个发现的配置文件路径；`sites` 是所有配置站点的平铺数组，`configs` 保留按配置分组的相同站点对象。没有配置时 `configPath` 为 `null`，两个数组为空。

```json
{
  "projectRoot": "C:\\Projects\\Example",
  "configPath": "C:\\Projects\\Example\\.vs\\config\\applicationhost.config",
  "sites": [{
    "name": "Example", "id": "1",
    "configPath": "C:\\Projects\\Example\\.vs\\config\\applicationhost.config",
    "physicalPath": "C:\\Projects\\Example\\Web", "physicalPathExists": true,
    "bindings": [{ "protocol": "http", "bindingInformation": "*:8080:localhost", "port": 8080, "host": "localhost", "url": "http://localhost:8080" }],
    "applications": [{ "path": "/", "physicalPath": "C:\\Projects\\Example\\Web", "physicalPathExists": true }]
  }],
  "configs": [{
    "configPath": "C:\\Projects\\Example\\.vs\\config\\applicationhost.config",
    "sites": [{
      "name": "Example", "id": "1",
      "configPath": "C:\\Projects\\Example\\.vs\\config\\applicationhost.config",
      "physicalPath": "C:\\Projects\\Example\\Web", "physicalPathExists": true,
      "bindings": [{ "protocol": "http", "bindingInformation": "*:8080:localhost", "port": 8080, "host": "localhost", "url": "http://localhost:8080" }],
      "applications": [{ "path": "/", "physicalPath": "C:\\Projects\\Example\\Web", "physicalPathExists": true }]
    }]
  }]
}
```

每个站点的 `physicalPath` 优先取根应用 `/` 的物理目录，否则取首个应用的物理目录；没有应用时为空串，`physicalPathExists` 为 `false`。每个站点携带自己的 `configPath`，跨多个配置文件时不依赖顶层路径判断归属。

## 验证范围

测试覆盖环境、白名单、safe/full 目标、经典 Windows PDB 签名、源码与 IL 双向映射、局部变量、参数、DLL-only Shadow Copy 回退、文件无锁、PE/进程位数、applicationhost XML，以及 x86/v4.5 和 x64/v4.8 WebForms 的真实 HTTP 200 与 Job 退出。

真实 DAP 测试覆盖完整四矩阵：

| WebForms 目标框架 | IIS Express x86 | IIS Express x64 |
| --- | --- | --- |
| .NET Framework 4.5 | 目录 / AppHost / 直接 IIS / Stop 握手 | 目录 / AppHost / 直接 IIS / Stop 握手 |
| .NET Framework 4.8 | 目录 / AppHost / 直接 IIS / Stop 握手 | 目录 / AppHost / 直接 IIS / Stop 握手 |

目录模式覆盖首个 HTTP 请求断点、条件判断、调用栈、局部变量、对象字段、数组、单步、HTTP 200 和运行中更新断点。目录与 AppHost wrapper 使用包含 `--clr v4.0` 的插件参数；AppHost 还通过普通 CLI `run` 验证 HTTP 服务。各矩阵分别验证 `disconnect { terminateDebuggee: true }` 和 `terminate` 后再 `disconnect` 的成功应答、正常退出及无新增 IIS Express 进程。附加测试先预热页面，再附加已加载模块，命中后分离并确认站点继续服务。CLI JSON 测试覆盖多个配置、平铺与分组契约、根目录选择和空结果。

## 许可证

产品运行依赖仅使用 MIT 的 dnlib、ClrDebug 和 .NET。xUnit 及 VSTest adapter 的 Apache-2.0 已获明确批准，仅用于测试，不进入产品发布目录。详见 [THIRD-PARTY.md](THIRD-PARTY.md)。
