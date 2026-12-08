# 更新记录

## 0.3.0

- 新增 WebForms 指令、服务器控件、属性和事件方法补全，以及事件处理器与指令文件路径的定义跳转。
- 新增 WF001–WF005 编辑时诊断，检查 runat、重复 ID、缺失处理方法、服务端块闭合及引用文件。模板和字段标签按非控件处理。
- 非 .NET 工作区过滤附加配置，附加列表按 IIS Express、IIS 工作进程和其他托管进程排序。
- 环境检查核对每个项目的目标框架包、WebApplication.targets、IIS Express 位数、Roslyn BuildHost-net472 与 .NET 10 SDK，并在面板展示补齐指引。
- 会话内缓存 netfxdbg 版本检查，要求 0.4.0 或更新版本，缺失或过旧时提供升级通知和操作入口。
- 对应 netfxdbg 0.4.0 的 DataRow 大小写匹配、值类型 func-eval、进程排序和 Roslyn 环境探测。

## 0.2.0

- 支持从工作区列表或系统文件选择器打开 `.sln` 所在目录。
- 新增清理、重新生成和解决方案构建，构建结束后将 MSBuild 错误和警告发布到 IDE，并清除过期诊断。
- 新增 WebForms 项向导，生成标记和配套文件，并使用可选的 `project.write` 权限登记到 `.csproj`。
- 支持通过 `netfxdbg` 一键附加调试。进程列表增加应用程序池和管理员权限提示，并支持通过保存的 PID 配置附加。

## 0.1.0

- 新增 WebForms 项目扫描、IIS Express 站点发现、运行配置和 Safe Build。
- 新增 IIS Express Services、WebForms 面板、环境检查和进程列表。
- 支持 WebForms 高亮、结构视图、折叠、项目树归组及代码隐藏文件切换。
- 修复 WebView 字符串消息和运行配置 Promise 的错误处理。
