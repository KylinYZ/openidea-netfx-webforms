# 更新记录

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
