# .NET Framework & WebForms for OpenIDEA

`kylinyz.netfx-webforms` 0.3.4 支持在 Windows 上用 OpenIDEA 插件 API 1.21 开发 .NET Framework 4.5–4.8 ASP.NET Web Forms 应用，需要 `netfxdbg >= 0.4.0`。

IIS Express 配置的「输出编码」可选择默认、GBK 或 UTF-8。显式选择 GBK 或 UTF-8 需要 `netfxdbg >= 0.4.2`。调试控制台直接接收解码后的文本。使用「运行」启动时，`netfxdbg` 将显式编码的输出转为 UTF-8，OpenIDEA 的全局控制台默认编码应设为 UTF-8。

1. 安装 Visual Studio MSBuild、项目对应的 .NET Framework 引用程序集和 IIS Express。在 [GitHub 仓库](https://github.com/KylinYZ/openidea-netfx-webforms)中运行 `debugger/scripts/install-local.ps1` 或从 [GitHub Releases](https://github.com/KylinYZ/openidea-netfx-webforms/releases) 安装 `netfxdbg`，并确保 OpenIDEA 能从 `PATH` 找到 `netfxdbg`。
2. 在原版 OpenIDEA 中安装 `.oiplugin` 后，打开项目文件夹并信任工作区。项目树展示目录时，插件自动发现 `.sln`、`.slnx` 或 `.csproj` 并显示解决方案资源管理器。可以从面板工具栏切换入口。在 **WebForms** 面板点 **扫描工作区 → 编辑运行配置**，选中已有的 IIS Express 配置，或用 **+** 新增 **ASP.NET Web Forms（IIS Express）**。
3. 从 **已发现的项目** 选择 Web 项目。选择 **直接目录 + 端口** 后，填写 `1` 到 `65535` 之间的端口并保存。使用 `applicationhost.config` 的项目可选择站点模式，端口取自站点绑定。站点路径过期时，核对配置中的物理路径，或切换到目录模式。仓库样例的完整操作见[中文验收手册](../docs/TESTING-zh-CN.md)。
4. 默认使用 **Safe Build**，跳过 `BeforeBuild`。**Full Build** 执行标准构建，可能运行项目的 `Web.config` 转换。面板还支持清理、重新生成和生成整个解决方案。构建期间可查看 **WebForms** 输出，结束后可从 IDE 诊断定位编译错误和警告。

**Services → IIS Express** 显示已发现的项目、站点和当前运行会话。**WebForms** 项目树将代码隐藏文件、Designer 与配置转换文件归组。按 `Ctrl+Alt+W` 循环打开标记、代码隐藏和 Designer 文件。Run Anything 支持 `webforms scan`、`webforms build-safe`、`webforms clean`、`webforms rebuild`、`webforms build-solution` 和 `webforms health` 等操作。

在「直接目录 + 端口」中开启 **允许局域网访问**，允许插件调用 `ipconfig.exe` 后会自动检测本机 IPv4。只有一个可用地址时自动填入，有多个时可从网卡列表选择，也可手填或点「重新检测」。运行和调试前会复查已保存的地址。运行或调试启动后，同网设备可打开表单中可复制的访问地址。在插件权限中允许读取所选 IIS Express 位数对应的模板，可选授予运行输出权限以识别端口占用和 HTTP 地址注册错误。若本机可以用 IPv4 访问而同网设备不能，请检查设备所在网络及 Windows 防火墙的入站设置。若 Windows 拒绝注册 HTTP 地址，请让管理员核对该 IPv4 和端口的 URL ACL。

在项目树中选择目标目录，运行 **WebForms：新建 WebForms 项…**，可以创建页面（`.aspx`）、用户控件（`.ascx`）或通用处理程序（`.ashx`）。向导生成对应文件并将它们登记到所属 `.csproj` 中，需要授予可选的 `project.write` 权限。

创建过程中写入失败时，解决权限或磁盘问题后，用相同目录、类型和名称再次运行向导。插件通过已有 `storage` 权限保存待完成计划，逐字节核对并复用已生成文件，继续创建缺失文件，并基于最新 `.csproj` 完成登记。已编辑或存在未保存修改的文件会阻止重试，用户可保留修改并选择新名称，或恢复生成内容后继续。当前命令 API 提供单文件原子替换，独占创建和比较后写入仍受 SDK 能力限制，创建时应避免其他进程同时写入这些路径。

在面板进程列表中点击 **附加**，即可用 `netfxdbg` 启动原生 Debug 附加。标有 **需要管理员权限** 的进程需要以管理员身份重启 OpenIDEA 后再附加。若工作区未发现内置附加配置，插件会打开保存的 PID 配置，点击 **Debug** 即可附加。

编辑 `.aspx`、`.ascx` 和 `.master` 时可补全指令、服务器控件、属性与代码隐藏中的事件处理方法。通过定义跳转打开事件方法或 `CodeBehind`、`CodeFile`、`MasterPageFile`、`Src` 引用文件，`~/` 按所属 Web 项目解析。WF001–WF005 实时检查缺少 `runat="server"`、重复服务器 ID、缺少事件方法、未闭合服务端块及不存在的引用文件。普通 HTML 客户端事件、脚本字符串以及模板和字段子标签按各自语义处理。

**环境与 Roslyn 状态** 会逐项目核对目标框架包和 IIS Express 位数，同时检查 WebApplication.targets、Roslyn BuildHost-net472 与 .NET 10 SDK。发现缺项时在报告和面板中给出安装入口。环境检查或启动准备会在本会话缓存已通过的 netfxdbg 版本。若探测失败，升级工具或授予 `process:netfxdbg` 权限后，重新运行 WebForms 体检即可再次探测。

## 构建插件

在插件目录运行 `cargo test`，然后运行 `./scripts/build.ps1` 生成 `dist/plugin.wasm`。该入口适用于本机与 Windows CI，通过 `CARGO_ENCODED_RUSTFLAGS` 将 Cargo 缓存和仓库路径分别映射到 `/cargo`、`/workspace`，避免将构建机绝对路径写进 WASM。参数以分隔符传递，支持含空格的路径，已有编译参数在构建后恢复。仓库根目录下的 CI 可运行 `./plugin/scripts/build.ps1`。

运行 `openidea-plugin check` 验证插件，运行 `openidea-plugin pack` 生成 `.oiplugin` 安装包，或运行 `openidea-plugin link` 让 OpenIDEA 直接加载当前插件目录。
