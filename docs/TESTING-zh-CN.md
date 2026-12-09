# WebForms 插件中文验收手册

使用仓库自带的 `FixtureWebForms48`（4.8、x64）和 `FixtureWebForms45`（4.5、x86）验收。两个样例均在本地 IIS Express 上运行。下文的 `18088` 和 `18085` 是示例端口，如有占用请选择其他端口。

## 1. 加载插件，运行中文体检

1. 打开 OpenIDEA 的 **设置 → 插件 → .NET Framework & WebForms**。开发链接安装点 **从磁盘重新加载**。安装包方式使用当前构建的 `.oiplugin`，重新安装后再继续。若提示批准进程执行权限，批准 `process:netfxdbg`。
2. 打开包含 `debugger`、`plugin` 和根 `README.md` 的仓库文件夹。在右侧 **WebForms** 面板点 **扫描工作区**。应出现 `FixtureWebForms45`（`v4.5 · x86`）与 `FixtureWebForms48`（`v4.8 · x64`）。
3. 点 **运行环境检查**，或从命令面板运行 **WebForms：检查环境与 Roslyn 状态**。中文界面应打开 **WebForms 环境与 Roslyn 体检**。核对 `netfxdbg` 为 `0.4.0` 或更高版本，至少一套 MSBuild 检测到 Web 应用程序生成目标，两种位数的 IIS Express 均可用，且 `v4.5`、`v4.8` 的引用程序集、`BuildHost-net472` 和 `.NET 10 SDK` 均被检测到。若需要验收 Roslyn 加载，再打开一个实际的 `.sln`，确认 C# 项目加载和 C# 定义跳转。

## 2. 设置端口并运行站点

1. 在右侧 WebForms 面板点 **编辑运行配置**。同一窗口也可从顶部运行配置下拉菜单的 **编辑配置…** 打开。
2. 如果列表已有 `FixtureWebForms48 (IIS Express)`，选中它并修改。新增时点 **+ → ASP.NET Web Forms（IIS Express）**，名称可填写 `FixtureWebForms48 (IIS Express)`。
3. 在 **已发现的项目** 中选 `FixtureWebForms48`，核对 Web 项目目录以 `debugger/tests/FixtureWebForms48` 结尾，并属于当前打开的仓库。尤其要检查以前从另一份工作区复制过来的配置。
4. 启动方式选 **直接目录 + 端口**，**IIS Express 端口**填 `18088`。位数选 **自动**或 `x64`，启动前编译选 **安全编译（推荐）**，编译配置选 `Debug`，起始网址填 `/Default.aspx`。预览应包含 `--bitness x64` 和 `--port 18088`。测试端口校验时可先填 `65536`，应提示范围错误，改回有效端口后提示应消失。
5. 点 **应用**或**确定**。重新打开配置，确认端口仍为 `18088`。在顶部运行配置下拉中选 `FixtureWebForms48 (IIS Express)`，点绿色 **运行**。浏览器打开 `http://localhost:18088/Default.aspx`，应显示 `Hello WebForms: 42 -> 84`，以及页面内联代码输出 `InlineAspx:99`。
6. 若端口已被占用，在 **编辑配置…** 换一个端口，保存后重试。启动后若首页返回 `404`，核对当前端口和 `/Default.aspx`。出现编译错误时，查看 **输出 → WebForms** 的第一条 MSBuild 错误，并检查选择的项目、目标框架包和 Web targets。目录模式可在面板显示 **IIS Express 站点 0** 时正常使用。

## 3. 验证断点、监视与附加

1. 先停止样例的运行会话。打开 `debugger/tests/FixtureWebForms48/Default.aspx.cs`，在 `BP_PAGE_LOAD` 所在行设断点。确认体检报告显示 `netfxdbg 0.4.1` 或更高版本，且运行配置已勾选 **启动后打开浏览器**。点 **调试**，就绪后默认浏览器应打开 `http://localhost:18088/Default.aspx`，首个页面请求应命中断点。检查 `count = 42`，单步越过后 `doubled = 84`，继续后浏览器收到页面响应。取消勾选再启动时，可手动访问同一地址验证断点。
2. 在 `debugger/tests/PartBFixture.cs` 的 `BP_PART_B` 设断点，访问 `http://localhost:18088/Default.aspx?collections=1`。命中后在监视窗口分别查看 `insensitiveTable.Rows[0]["customername"]`（`"Two"`）、`timestamp.ToString()`（有效日期字符串，显示格式随系统区域变化）与 `point.Sum`（`6`）。
3. 停止调试。以 **运行** 启动同一站点，打开 WebForms 面板，在 **运行中的进程（附加调试）** 点 **刷新**。样例的 `iisexpress.exe` 应出现在列表前部。只选择本次样例对应的 PID 点 **附加**，再次访问页面确认断点命中。完成后结束调试，再停止样例的运行会话。
4. 对 `FixtureWebForms45` 再执行第 2 节和本节第 1 步的启动及断点验证，使用端口 `18085`、位数 **自动**或 `x86`。测试完成后停止两个样例会话。

## 4. 验证补全、定义跳转和标记诊断

打开 `debugger/tests/FixtureWebForms48/Default.aspx`。以下修改逐项测试后立即撤销，运行样例前恢复原始内容。

| 验收项 | 操作 | 预期 |
| --- | --- | --- |
| 指令补全 | 临时键入 `<%@ ` 并触发补全 | 出现 `Page`、`Register` 等候选项 |
| 控件补全 | 在 `<form>` 内临时输入 `<asp:` | 出现 `Button`、`TextBox` 等候选项 |
| 事件方法补全与跳转 | 临时添加 `<asp:Button ID="TestButton" runat="server" OnClick="" />`。在事件引号内触发补全，选择 `Page_Load`，再对该名称执行 **转到定义** | 跳到 `Default.aspx.cs` 的 `Page_Load` 方法声明 |
| 路径跳转 | 对现有 `CodeBehind="Default.aspx.cs"` 执行 **转到定义**。再临时换成 `CodeBehind="~/Default.aspx.cs"` 重复 | 两种写法均打开当前 Web 项目里的代码隐藏文件 |
| `WF001` | 临时去掉 `<asp:Literal>` 的 `runat="server"` | 提示缺少服务器标记 |
| `WF002` | 在同一 `<form>` 内复制 `<asp:Literal>` 并保留相同 `ID` | 提示服务器控件 ID 重复 |
| `WF003` | 把临时按钮的 `OnClick` 值换成 `NoSuchHandler` | 提示在代码隐藏文件中找不到事件方法 |
| `WF004` | 在文件末尾临时加一个没有 `%>` 的 `<%` | 提示服务端块未闭合 |
| `WF005` | 将 `CodeBehind` 临时改为 `NoSuchFile.cs` | 提示引用文件不存在 |

撤销每个错误后，对应诊断应消失。可追加正常的 HTML 客户端 `onclick`、脚本字符串和 `<asp:TemplateField>` 样例，确认不会产生服务器事件或缺少 `runat` 的误报。
