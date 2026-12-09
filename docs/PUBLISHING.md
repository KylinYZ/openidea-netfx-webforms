# 发布手册 / Publishing runbook

本手册覆盖 `kylinyz.netfx-webforms` 插件、`netfxdbg` CLI 和社区市场登记。目标版本为插件 `0.3.0` 与 `netfxdbg 0.4.1`。发布负责人按以下步骤配置签名、创建 Tag、提交市场 PR，并按需发布 NuGet 工具。

The workflow runs the debugger and plugin tests, then packages the CLI bundle, NuGet tool, plugin archive and marketplace registration draft. Versioned filenames and URLs come from `plugin/plugin.toml`, `debugger/src/NetFxDbg.Cli/NetFxDbg.Cli.csproj` and the pushed tag. A release tag must equal `v` followed by the plugin manifest version. Run repository-relative commands from the repository root.

## 1. 发布者密钥 / Publisher key

在仓库外、仅发布负责人可访问的私密目录创建一次 Ed25519 发布者密钥。`openidea-plugin keygen` 输出登记市场时需要的公钥，重复运行会拒绝覆盖已有密钥。以下命令可单独执行。

```powershell
$ErrorActionPreference = 'Stop'
$keyPath = Join-Path $env:USERPROFILE '.openidea-signing/kylinyz.key'
openidea-plugin keygen $keyPath
if ($LASTEXITCODE -ne 0) { throw 'Publisher key generation failed.' }
```

将私钥备份到受控密钥管理服务，并保留命令输出的公钥。

- 仓库 `.gitignore` 屏蔽 `*.key`、`*.pem`、`publisher.key` 和 `secrets/`。私钥应始终保存在仓库外的受控目录。
- 市场索引登记命令输出的公钥，GitHub Actions Secret 保管用于签名的私钥。
- 如需轮换，使用 `openidea-plugin endorse` 或带 `--previous-key` 的索引命令让旧密钥背书新密钥，避免已安装用户被要求确认签名者变更。

### 配置 GitHub Secret

在 GitHub 的 Settings → Secrets and variables → Actions 中配置仓库 Secret `OPENIDEA_SIGNING_KEY`。工作流支持以下两种输入。

- `keygen` 文件的原文内容（32 字节 seed 的 Base64 文本）；
- 对该 UTF-8 文件整体再做一次 Base64 后的单行字符串。

这里的文件原文是 `openidea-plugin keygen` 生成的 Base64 seed 文本。工作流将其规范化后写入 `$RUNNER_TEMP` 的唯一临时文件，调用 `pack --key <file> --publisher kylinyz --out <archive>`，并在 `finally` 中删除临时文件。签名前已将 Secret 从子进程环境移除，规范化后的值另加日志掩码。未配置 Secret 时会生成无签名包，日志给出配置提示。配置错误的 Secret 会导致发布失败。

也可以用已登录的 `gh` CLI 配置 Secret。以下命令可单独执行，密钥内容通过标准输入传递。

```powershell
$ErrorActionPreference = 'Stop'
$keyPath = Join-Path $env:USERPROFILE '.openidea-signing/kylinyz.key'
Get-Content -LiteralPath $keyPath -Raw |
    gh secret set OPENIDEA_SIGNING_KEY --repo KylinYZ/openidea-netfx-webforms
if ($LASTEXITCODE -ne 0) { throw 'Signing secret configuration failed.' }
```

## 2. 打 Tag 并生成 Release

确认本地测试、`openidea-plugin check plugin`、打包后的检查和 main 分支 CI 全部通过。发布负责人随后创建与 `plugin.toml` 一致的 Tag。本次目标 Tag 为 `v0.3.0`。以下命令在仓库根目录可单独执行，自动读取清单版本并在关键命令失败时停止。

```powershell
$ErrorActionPreference = 'Stop'
$manifest = (Get-Content -LiteralPath plugin/plugin.toml -Raw) -split '(?m)^[ \t]*\[', 2 | Select-Object -First 1
$versions = [regex]::Matches($manifest, '(?m)^version\s*=\s*"([^"]+)"\s*(?:#.*)?$')
if ($versions.Count -ne 1) { throw 'Expected one plugin version.' }
$tag = "v$($versions[0].Groups[1].Value)"
git fetch origin --tags
if ($LASTEXITCODE -ne 0) { throw 'Fetching tags failed.' }
git tag $tag
if ($LASTEXITCODE -ne 0) { throw 'Creating release tag failed.' }
git push origin $tag
if ($LASTEXITCODE -ne 0) { throw 'Pushing release tag failed.' }
```

在 Actions 中选择对应 Tag 的 Release 运行并确认成功。可用 `gh run list --workflow release.yml` 查找运行编号，再用 `gh run watch <run-id> --exit-status` 等待结果。Release 工作流按以下顺序处理。

1. 动态读取插件 id/version 与 CLI PackageId/Version，并校验 Tag 与插件版本一致。
2. 运行调试器和插件全部测试、JavaScript 语法检查、插件构建和清单检查。
3. Release 发布 `netfxdbg`、打包 NuGet 工具并核对实际 CLI 版本。
4. 使用可选 Secret 签名插件，执行 `openidea-plugin check`。
5. 生成 `kylinyz.netfx-webforms.marketplace.toml`，填入 GitHub Release 下载 URL、实测 SHA-256 和建议文件模式。
6. 为所有产物生成 `SHA256SUMS.txt`，创建 GitHub Release 并上传资产。

正式 Tag 会创建 GitHub Release。`workflow_dispatch` 可手动运行相同的测试与打包，资产保存到该运行的 `release-assets` artifact。手动分支运行生成的市场草稿使用预计 Tag 的 URL，提交市场前需要对应 Release 实际存在。

资产包含 `netfxdbg-<cli-version>-win-x64.zip`、`<PackageId>.<cli-version>.nupkg`、`<plugin-id>-<plugin-version>.oiplugin`、`<plugin-id>.marketplace.toml` 和 `SHA256SUMS.txt`。ZIP 保留两个 `engines` 子目录。发布后核对下载包的哈希，并对下载的 `.oiplugin` 运行 `openidea-plugin check`。

## 3. 提交社区市场登记

市场仓库为 [l0ng-ai/openidea-plugins](https://github.com/l0ng-ai/openidea-plugins)。登记目标文件为 `plugins/kylinyz.netfx-webforms.toml`。发布时先核对该仓库当前 README、发布者公钥登记结构和插件 schema，并按其要求调整草稿。

1. Fork `l0ng-ai/openidea-plugins` 并创建工作分支。
2. 登记发布者 `kylinyz` 与第 1 步得到的公钥，声明其对 `kylinyz.*` 插件 ID 前缀的所有权，并按仓库要求关联可变更该登记的 GitHub 账号。
3. 首次登记时，将 Release 中的 `kylinyz.netfx-webforms.marketplace.toml` 复制为市场仓库的 `plugins/kylinyz.netfx-webforms.toml`。草稿包含顶层 `repository`、`suggest` 和一个 `[[versions]]` 条目，其中 `version` 为插件版本，`package` 为下载 URL，`sha256` 为插件包的 SHA-256。已有登记时，保留原有配置及版本记录，只追加新版本的 `[[versions]]` 条目。提交前核对下载 URL 与 SHA-256。
4. 向上游仓库提交 PR。PR 描述应包含 Release URL、已登记公钥来源、权限与自动更新说明。
5. 等待维护者审查和 CI 检查，通过后确认市场索引已收录并能安装。

签名包的发布者身份由市场索引中登记的公钥验证。市场登记只提交公钥和插件元数据，私钥保存在受控目录和 Actions Secret。

## 4. 可选 NuGet 工具发布

NuGet.org 发布由负责人按需执行。先将 GitHub Release 中的 `.nupkg` 下载到仓库的 `dist/release-assets/`，核对 SHA-256，并在当前 PowerShell 会话设置受保护的 `NUGET_API_KEY` 环境变量。以下命令在仓库根目录可单独执行。

```powershell
$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($env:NUGET_API_KEY)) { throw 'Set NUGET_API_KEY in this session first.' }
[xml]$project = Get-Content -LiteralPath debugger/src/NetFxDbg.Cli/NetFxDbg.Cli.csproj -Raw
$versions = @($project.SelectNodes('/Project/PropertyGroup/Version'))
$packageIds = @($project.SelectNodes('/Project/PropertyGroup/PackageId'))
if ($versions.Count -ne 1 -or $packageIds.Count -ne 1) { throw 'Expected one CLI version and PackageId.' }
$package = "dist/release-assets/$($packageIds[0].InnerText).$($versions[0].InnerText).nupkg"
if (-not (Test-Path -LiteralPath $package -PathType Leaf)) { throw 'Download the matching release package first.' }
dotnet nuget push $package --source https://api.nuget.org/v3/index.json --api-key $env:NUGET_API_KEY
if ($LASTEXITCODE -ne 0) { throw 'NuGet tool publication failed.' }
```

执行前核对包名和版本与 GitHub Release 资产一致，并检查 NuGet.org 上的版本状态。将 API key 保存在密钥管理服务中。

## 5. 发布前检查清单

- `plugin/plugin.toml` 版本和 `NetFxDbg.Cli.csproj` 版本已更新，`CHANGELOG.md` 和 README 描述与实际功能一致。
- 本地和 Release 工作流测试全部通过，插件包 `openidea-plugin check` 通过。
- 需要签名时已配置 `OPENIDEA_SIGNING_KEY`，Release 日志显示签名成功。
- GitHub Release 含 ZIP、`.nupkg`、`.oiplugin`、市场草稿和 `SHA256SUMS.txt`，下载 URL 与市场草稿一致。
- 市场登记包含公钥、下载 URL、摘要和业务信息，隐私与私钥扫描通过。
