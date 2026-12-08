# .NET Framework & WebForms for OpenIDEA

`kylinyz.netfx-webforms` 支持在 Windows 上用 OpenIDEA 插件 API 1.21 开发 .NET Framework 4.5–4.8 ASP.NET Web Forms 应用。

1. 安装 Visual Studio MSBuild、项目对应的 .NET Framework 引用程序集和 IIS Express。在 [GitHub 仓库](https://github.com/KylinYZ/openidea-netfx-webforms)中运行 `debugger/scripts/install-local.ps1` 或从 [GitHub Releases](https://github.com/KylinYZ/openidea-netfx-webforms/releases) 安装 `netfxdbg`，并确保 OpenIDEA 能从 `PATH` 找到 `netfxdbg`。
2. 打开 `.sln` 所在目录，在 **WebForms** 面板运行 **Scan Workspace**。用 **Create/Update Run Config** 保存 IIS Express 配置。
3. 在运行配置里选择目录和端口，或选择 `applicationhost.config` 和站点。站点路径过期时，核对配置中的物理路径，或切换到目录模式。
4. 默认使用 **Safe Build**，跳过 `BeforeBuild`。**Full Build** 执行标准构建，可能运行项目的 `Web.config` 转换。编译失败时可在 **WebForms** 输出通道查看详情。

**Services → IIS Express** 显示已发现的项目、站点和当前运行会话。**WebForms** 项目树将代码隐藏文件、Designer 与配置转换文件归组。按 `Ctrl+Alt+W` 循环打开标记、代码隐藏和 Designer 文件。Run Anything 支持 `webforms scan`、`webforms build-safe`、`webforms health` 等操作。

进程列表通过 `netfxdbg ps --json` 显示可选 PID；当前 SDK 没有面向插件的按 PID 附加接口。附加入口显示所选 PID 和说明。运行配置的 Debug 入口使用已声明的 `netfxdbg` 适配器。

## 构建插件

在插件目录运行 `cargo test`，然后运行 `openidea-plugin build` 生成 `dist/plugin.wasm`。运行 `openidea-plugin check` 验证插件，运行 `openidea-plugin pack` 生成 `.oiplugin` 安装包，或运行 `openidea-plugin link` 让 OpenIDEA 直接加载当前插件目录。
