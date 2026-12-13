# 更新记录

## 0.3.3

- 在插件包内附带项目的 MIT 许可，以及 OpenIDEA Rust 插件 SDK 的 Apache-2.0 许可和署名。

## 0.3.2

- 为 OpenIDEA 社区插件市场提供 Ed25519 签名包和登记草稿。

## 0.3.1

- 在原版 OpenIDEA 中自动发现 `.sln`、`.slnx` 和 `.csproj`，打开解决方案资源管理器。工作区有多个解决方案时，可双击候选并在重开时恢复选择，也可从工具栏切换。
- 项目树展示解决方案文件夹、项目引用、链接文件及 WebForms 配套文件。按需加载展开的分支，工作区关闭后释放缓存。
- 改进 WebForms 自定义控件补全、定义跳转和诊断，并支持 `.ashx` 处理程序及代码隐藏文件之间的导航。
- IIS Express 运行/调试配置新增「输出编码」。选择 GBK 或 UTF-8 需要配套的 netfxdbg 0.4.2。

## 0.3.0

- 新增 WebForms 指令、服务器控件、属性和事件方法补全，以及事件处理器与指令文件路径的定义跳转。
- 新增 WF001–WF005 编辑时诊断，检查 runat、重复 ID、缺失处理方法、服务端块闭合及引用文件。模板和字段标签按非控件处理。
- 非 .NET 工作区过滤附加配置，附加列表按 IIS Express、IIS 工作进程和其他托管进程排序。
- 环境检查核对每个项目的目标框架包、WebApplication.targets、IIS Express 位数、Roslyn BuildHost-net472 与 .NET 10 SDK，并在面板展示补齐指引。
- 扫描工作区后可从原生运行配置编辑器选择 Web 项目并设置 IIS Express；配置不再由扫描过程自动创建或覆盖。
- 环境与 Roslyn 体检提供中文报告。仅缓存已通过的 netfxdbg 版本，探测失败后可在同一会话重试。
- 运行配置启用自动打开浏览器时，调试会在 IIS Express 就绪且 DAP 完成配置后打开起始网址。
- 要求 netfxdbg 0.4.0 或更高版本；0.4.1 增加调试启动后的浏览器就绪检测与打开功能。
- DataRow 列名按表的大小写规则匹配，值类型支持 func-eval，附加进程排序并改进 Roslyn 环境探测。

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
