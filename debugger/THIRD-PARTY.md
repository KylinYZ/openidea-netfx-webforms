# 第三方依赖

未引入 vsdbg、DIA/COM PDB reader 或私有调试器二进制。

| 依赖 | 版本 | 包声明/许可文件 | 状态 |
| --- | --- | --- | --- |
| dnlib | 4.5.0 | MIT | 符合 MIT 要求 |
| ClrDebug | 0.3.4 | 包内 LICENSE 为 MIT | 符合 MIT 要求 |
| Microsoft.NET.Test.Sdk / TestHost / ObjectModel / CodeCoverage | 17.12.0 | MIT | 符合 MIT 要求 |
| Newtonsoft.Json | 13.0.1 | MIT | 符合 MIT 要求 |
| System.Reflection.Metadata | 1.6.0 | corefx MIT | 符合 MIT 要求 |
| xunit / xunit.core / xunit.assert / extensibility | 2.9.3 | Apache-2.0 | 已批准，仅用于测试，不随运行产品发布 |
| xunit.analyzers | 1.18.0 | Apache-2.0 | 已批准，仅用于测试构建 |
| xunit.runner.visualstudio | 3.0.2 | Apache-2.0 | 已批准，仅用于测试执行 |
| xunit.abstractions | 2.0.3 | xUnit 许可 | 已批准，仅用于测试 |

核查依据：还原包内 `.nuspec` 与 ClrDebug 的 LICENSE，以及 xUnit 官方许可：

- https://github.com/xunit/xunit/blob/main/LICENSE
- https://github.com/xunit/visualstudio.xunit/blob/main/License.txt
- https://xunit.net/

运行产品 `NetFxDbg.Core`、`NetFxDbg.Engine`、`NetFxDbg.Cli` 只引用 MIT 的 dnlib、ClrDebug 和 .NET。xUnit 的 Apache-2.0 已获得用户明确批准，仅存在于 `NetFxDbg.Tests` 依赖树，不得复制到 CLI 或两个引擎的发布目录。Microsoft 测试平台及其传递依赖同样仅用于测试。未将 Apache-2.0 包重新标注为 MIT。
