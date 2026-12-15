use crate::WebFormsPlugin;
use crate::run_config;
use crate::scanner::{AppHostSite, WorkspaceScan, normalize_windows_path, url_port};
use crate::solution_view;
use openidea_plugin::details::{Details, Pane, Tab};
use openidea_plugin::host::{self, Command, Project};
use openidea_plugin::views::{Body, Button, TreeItem, View, ViewEvent, Viewport, Views};
use openidea_plugin::{
    ConsoleLinkRule, ConsoleRule, ContentTab, Error, Invocation, NotificationAction,
    NotificationLevel, PickItem, RunConfigDraft, StatusItem,
};
use serde_json::{Value, json};
use std::fmt::Write;

pub const SERVICES: &str = "iis-express-services";
pub const PANEL: &str = "webforms-panel";
pub const RELEASES_URL: &str = "https://github.com/KylinYZ/openidea-netfx-webforms/releases";
pub const MIN_NETFXDBG_VERSION: (u32, u32, u32) = (0, 4, 0);
pub const NETFXDBG_BROWSER_VERSION: DebuggerVersion = (0, 4, 1);
pub const NETFXDBG_OUTPUT_ENCODING_VERSION: DebuggerVersion = (0, 4, 2);
pub type DebuggerVersion = (u32, u32, u32);

pub fn report_browser_error(error: &Error) {
    let title = if is_chinese_locale() {
        "无法打开 IIS Express 站点"
    } else {
        "Could not open the IIS Express site"
    };
    host::notify(NotificationLevel::Warning, title, &error.to_string());
}

pub(crate) fn is_chinese_locale() -> bool {
    host::locale()
        .split(['-', '_'])
        .next()
        .is_some_and(|language| language.eq_ignore_ascii_case("zh"))
}

#[derive(Debug)]
pub(crate) enum DebuggerVersionIssue {
    Unavailable,
    TooOld(DebuggerVersion),
    PermissionDenied,
}

pub fn parse_debugger_version(output: &str) -> Option<DebuggerVersion> {
    let mut words = output.trim_start_matches('\u{feff}').split_whitespace();
    if words.next()? != "netfxdbg" {
        return None;
    }
    let version = words.next()?;
    let mut parts = version.split('.');
    let result = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    (parts.next().is_none() && words.next().is_none()).then_some(result)
}

pub(crate) fn check_debugger_version(
    output: Option<&str>,
) -> Result<DebuggerVersion, DebuggerVersionIssue> {
    match output.and_then(parse_debugger_version) {
        Some(version) if version >= MIN_NETFXDBG_VERSION => Ok(version),
        Some(version) => Err(DebuggerVersionIssue::TooOld(version)),
        None => Err(DebuggerVersionIssue::Unavailable),
    }
}

pub fn ensure_debugger_version(
    plugin: &mut WebFormsPlugin,
    project: Option<&Project>,
) -> Result<(), Error> {
    if plugin.debugger_version.is_some() {
        return Ok(());
    }
    let probe =
        match host::run_command(&Command::new("netfxdbg").args(["--version"]), project, None) {
            Ok(output) if output.status == Some(0) => check_debugger_version(Some(&output.stdout)),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(Error::Denied(_)) => Err(DebuggerVersionIssue::PermissionDenied),
            _ => Err(DebuggerVersionIssue::Unavailable),
        };
    let issue = match probe {
        Ok(version) => {
            plugin.debugger_version = Some(version);
            return Ok(());
        }
        Err(issue) => issue,
    };

    let chinese = is_chinese_locale();
    let (title, upgrade_label, panel_label) = if chinese {
        ("netfxdbg 未就绪", "查看升级说明", "打开面板")
    } else {
        ("netfxdbg is not ready", "View upgrade guide", "Open panel")
    };
    let reason = match (issue, chinese) {
        (DebuggerVersionIssue::PermissionDenied, true) => "请在 OpenIDEA 的插件权限中允许 `process:netfxdbg`，然后重新运行 WebForms 体检。".into(),
        (DebuggerVersionIssue::PermissionDenied, false) => "Allow `process:netfxdbg` in OpenIDEA's plugin permissions, then run the WebForms health check again.".into(),
        (issue, chinese) => {
            let reason = match (issue, chinese) {
                (DebuggerVersionIssue::TooOld((major, minor, patch)), true) => format!("当前版本为 netfxdbg {major}.{minor}.{patch}。"),
                (DebuggerVersionIssue::TooOld((major, minor, patch)), false) => format!("The installed version is netfxdbg {major}.{minor}.{patch}."),
                (_, true) => "找不到 netfxdbg，或无法读取有效版本。".into(),
                (_, false) => "netfxdbg is missing or did not report a valid version.".into(),
            };
            let (major, minor, patch) = MIN_NETFXDBG_VERSION;
            if chinese {
                format!("{reason}\n请运行 debugger/scripts/install-local.ps1，或从 {RELEASES_URL} 安装 netfxdbg {major}.{minor}.{patch} 或更高版本，然后重新运行 WebForms 体检。")
            } else {
                format!("{reason}\nRun debugger/scripts/install-local.ps1 or install netfxdbg {major}.{minor}.{patch} or later from {RELEASES_URL}, then run the WebForms health check again.")
            }
        }
    };
    let _ = host::output_append("WebForms", &format!("{reason}\n"));
    if !plugin.debugger_version_notice_shown {
        let _ = host::output_reveal("WebForms");
        plugin.debugger_version_notice_shown = host::notify_with_actions(
            NotificationLevel::Warning,
            title,
            &reason,
            &[
                NotificationAction::new(upgrade_label, "debugger-upgrade-guide"),
                NotificationAction::new(panel_label, "open-panel"),
            ],
        )
        .is_ok();
    }
    Err(Error::Failed(reason))
}

pub fn console_link_rules() -> Vec<ConsoleLinkRule> {
    [
        r#"http://localhost:[0-9]+(?:/[^\s<>"']*)?"#,
        r#"https://localhost:[0-9]+(?:/[^\s<>"']*)?"#,
        r#"http://127\.0\.0\.1:[0-9]+(?:/[^\s<>"']*)?"#,
        r#"https://127\.0\.0\.1:[0-9]+(?:/[^\s<>"']*)?"#,
        r#"http://\[::1\]:[0-9]+(?:/[^\s<>"']*)?"#,
        r#"https://\[::1\]:[0-9]+(?:/[^\s<>"']*)?"#,
    ]
    .into_iter()
    .map(|pattern| {
        ConsoleLinkRule::new(pattern, "open-console-url")
            .ignore_case()
            .tooltip("Open local site")
            .foreground("bright-blue")
            .style("underline")
    })
    .collect()
}

pub fn console_highlight_rules() -> Vec<ConsoleRule> {
    [
        (r"\berror\s+CS[0-9]+\b", "red"),
        (r"\berror\s+MSB[0-9]+\b", "red"),
        (r"\bwarning\s+CS[0-9]+\b", "yellow"),
        (r"\bwarning\s+MSB[0-9]+\b", "yellow"),
    ]
    .into_iter()
    .map(|(pattern, color)| ConsoleRule::new(pattern).ignore_case().foreground(color))
    .collect()
}

pub fn http_url(url: &str) -> bool {
    url_port(url).is_some()
        && !url.contains(|character: char| {
            character.is_whitespace() || character.is_control() || character == '\\'
        })
}

pub fn open_console_url(argument: &str) -> Result<(), Error> {
    let parsed = serde_json::from_str::<Value>(argument).unwrap_or(Value::Null);
    let url = parsed
        .as_str()
        .or_else(|| {
            ["text", "match", "url"]
                .into_iter()
                .find_map(|key| parsed[key].as_str())
        })
        .unwrap_or(argument)
        .trim();
    if !http_url(url) {
        return Err(Error::Failed("Select an HTTP or HTTPS site URL.".into()));
    }
    host::open_url(url)
}

pub fn update_status_bar(project_count: usize, running_count: usize) {
    host::set_status_item(
        "webforms-status",
        &StatusItem {
            text: format!("WebForms {project_count} · IIS {running_count}"),
            tooltip: Some(format!(
                "{project_count} WebForms projects, {running_count} active IIS Express runs"
            )),
            command: Some("open-panel".into()),
        },
    );
}

fn cli_json(project: Option<&Project>, args: &[&str]) -> Result<Value, Error> {
    let output = host::run_command(&Command::new("netfxdbg").args(args), project, None).map_err(
        |error| match error {
            Error::Cancelled => Error::Cancelled,
            error => Error::Failed(format!(
                "Could not start netfxdbg {}. Check installation and permissions: {error}",
                args[0]
            )),
        },
    )?;
    if output.status != Some(0) {
        return Err(Error::Failed(format!(
            "netfxdbg {} failed ({:?}): {}",
            args[0],
            output.status,
            output.stderr.trim()
        )));
    }
    serde_json::from_str(output.stdout.trim_start_matches('\u{feff}'))
        .map_err(|error| Error::Failed(format!("Invalid JSON from netfxdbg {}: {error}", args[0])))
}

pub fn health(
    plugin: &mut WebFormsPlugin,
    project: Option<&Project>,
    force: bool,
) -> Result<Value, Error> {
    ensure_debugger_version(plugin, project)?;
    let key = project.map(Project::root).transpose()?.unwrap_or_default();
    if !force && let Some(env) = plugin.environments.get(&key) {
        return Ok(env.clone());
    }
    let mut env = cli_json(project, &["env", "--json"])?;
    let object = env
        .as_object_mut()
        .ok_or_else(|| Error::Failed("netfxdbg env did not return an object.".into()))?;
    for field in ["msbuilds", "frameworks"] {
        if object.get(field).and_then(Value::as_array).is_none() {
            object.insert(field.into(), json!([]));
        }
    }
    if let Some((major, minor, patch)) = plugin.debugger_version {
        object.insert(
            "netfxdbgVersion".into(),
            json!(format!("{major}.{minor}.{patch}")),
        );
    }
    plugin.environments.insert(key, env.clone());
    Ok(env)
}

pub fn health_command(plugin: &mut WebFormsPlugin, project: Option<&Project>) -> Result<(), Error> {
    let task = host::begin_task("Checking WebForms environment…", true);
    task.report(0, None, Some("Discovering installed WebForms tools…"));
    let env = health(plugin, project, true)?;
    let scan = project
        .map(|project| plugin.scan_with_task(project, false, Some(&task)))
        .transpose()?;
    let (tab, summary) = health_report(&env, scan.as_ref());
    let output = if host::open_content_tab(&tab).is_ok() {
        summary
    } else {
        format!("{summary}\n{}", tab.content)
    };
    host::output_append("WebForms", &output).ok();
    post(PANEL, &json!({ "type": "panel-state", "env": env })).ok();
    Ok(())
}

fn tool_label(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Bool(true) => Some("Detected".into()),
        Value::Object(_) => {
            let parts: Vec<_> = [
                value["displayName"].as_str().or(value["name"].as_str()),
                value["version"].as_str(),
                value["path"].as_str().or(value["msbuildPath"].as_str()),
            ]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect();
            (!parts.is_empty()).then(|| parts.join(" · "))
        }
        _ => None,
    }
}

pub(crate) fn health_report(env: &Value, scan: Option<&WorkspaceScan>) -> (ContentTab, String) {
    let chinese = is_chinese_locale();
    let tr = |en: &'static str, zh: &'static str| if chinese { zh } else { en };
    let detected = tr("Detected", "已检测到");
    let missing = tr("Not detected", "未检测到");
    let title = tr("WebForms Health Check", "WebForms 环境与 Roslyn 体检");
    let mut report = format!("# {title}\n\n");
    if let Some(version) = env["netfxdbgVersion"].as_str() {
        let label = tr("netfxdbg version", "netfxdbg 版本");
        writeln!(report, "- **{label}** — {version}\n").unwrap();
    }
    report.push_str("## Visual Studio MSBuild\n\n");
    let builds: Vec<_> = env["msbuilds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| tool_label(entry).map(|label| (entry, label)))
        .collect();
    if builds.is_empty() {
        report.push_str(tr("Install Visual Studio or Build Tools with MSBuild and the Web development build tools.\n", "请安装 Visual Studio 或 Build Tools，并勾选 MSBuild 和 Web 开发生成工具。\n"));
    }
    for (entry, label) in &builds {
        let web_targets = match entry["hasWebTargets"].as_bool() {
            Some(true) => tr(
                " (Web Application targets detected)",
                "（已检测到 Web 应用程序生成目标）",
            ),
            Some(false) => tr(
                " (Web Application targets missing)",
                "（缺少 Web 应用程序生成目标）",
            ),
            None => "",
        };
        writeln!(report, "- {label}{web_targets}").unwrap();
    }
    if !env["msbuilds"]
        .as_array()
        .is_some_and(|builds| builds.iter().any(|build| build["hasWebTargets"] == true))
    {
        report.push_str(tr("\nIn Visual Studio Installer, select the ASP.NET and web development workload (ASP.NET 和 Web 开发) to install Microsoft.WebApplication.targets.\n", "\n请在 Visual Studio Installer 中勾选「ASP.NET 和 Web 开发」，安装 `Microsoft.WebApplication.targets`。\n"));
    }

    report.push_str("\n## IIS Express\n\n");
    let iis = [
        tool_label(&env["iisExpressX86"]).or_else(|| tool_label(&env["iisExpress"]["x86"])),
        tool_label(&env["iisExpressX64"]).or_else(|| tool_label(&env["iisExpress"]["x64"])),
    ];
    for (bitness, executable) in ["x86", "x64"].into_iter().zip(&iis) {
        let status = executable
            .as_deref()
            .unwrap_or(tr("Executable not detected", "未检测到可执行文件"));
        writeln!(report, "- **{bitness}** — {status}").unwrap();
    }

    report.push_str(tr(
        "\n## .NET Framework 4.x Reference Assemblies\n\n",
        "\n## .NET Framework 4.x 引用程序集\n\n",
    ));
    let frameworks: Vec<_> = env["referenceAssemblies"]
        .as_array()
        .or_else(|| env["frameworks"].as_array())
        .into_iter()
        .flatten()
        .filter_map(tool_label)
        .collect();
    let versions = if frameworks.is_empty() {
        tr(
            "None detected. Install the targeting packs required by the project.",
            "未检测到引用程序集。请安装项目所需的目标框架包。",
        )
        .into()
    } else {
        frameworks.join(", ")
    };
    let versions_label = tr("Detected versions", "检测到的版本");
    writeln!(report, "{versions_label} — {versions}\n").unwrap();
    for version in ["v4.5", "v4.8"] {
        let status = if frameworks
            .iter()
            .any(|value| value.eq_ignore_ascii_case(version))
        {
            detected
        } else {
            missing
        };
        writeln!(report, "- **{version}** — {status}").unwrap();
    }

    report.push_str(tr(concat!(
        "\n## Roslyn Language Server & `.sln` Readiness\n\n",
        "OpenIDEA's built-in `roslyn-language-server` uses `BuildHost-net472` for legacy ",
        "`.NET Framework` `.csproj` and `.sln` files. Install a .NET SDK and Visual Studio ",
        "MSBuild with the required targeting packs. OpenIDEA auto-loads a `.sln` in the ",
        "workspace. This report checks discovery and prerequisites reported by netfxdbg. ",
        "Roslyn startup and solution loading are not probed.\n\n",
    ), concat!(
        "\n## Roslyn 语言服务器与解决方案环境\n\n",
        "OpenIDEA 内置的 `roslyn-language-server` 通过 `BuildHost-net472` 读取传统 .NET Framework 项目。",
        "以下结果来自 netfxdbg 的工具探测。Roslyn 能否启动并加载项目，请在 IDE 中打开 `.sln` 验证。\n\n",
    )));
    let (build_host, sdk10) = roslyn_readiness(env);
    writeln!(
        report,
        "- **BuildHost-net472** — {}",
        if build_host { detected } else { missing }
    )
    .unwrap();
    writeln!(
        report,
        "- **.NET 10 SDK** — {}",
        if sdk10 { detected } else { missing }
    )
    .unwrap();
    if !build_host || !sdk10 {
        report.push_str(tr("In OpenIDEA, open Settings → Languages and frameworks → Language servers (设置 → 语言和框架 → 语言服务器), install Roslyn, and install the .NET 10 SDK.\n", "请在 OpenIDEA「设置 → 语言和框架 → 语言服务器」安装 Roslyn，并安装 .NET 10 SDK。\n"));
    }
    if let Some(path) = env["roslyn"]["buildHostNet472Path"].as_str() {
        writeln!(report, "- BuildHost — `{path}`").unwrap();
    }
    match scan {
        Some(scan) if !scan.solutions.is_empty() => {
            for solution in &scan.solutions {
                writeln!(report, "- `{}`", solution.path).unwrap();
            }
        }
        Some(_) => report.push_str(tr(
            "No `.sln` files detected in the workspace.\n",
            "工作区中未检测到 `.sln` 文件。\n",
        )),
        None => report.push_str(tr(
            "Open a workspace to check for `.sln` files.\n",
            "请打开工作区以检查 `.sln` 文件。\n",
        )),
    }

    report.push_str(tr(
        "\n## Workspace WebForms Audit\n\n",
        "\n## 工作区 WebForms 项目检查\n\n",
    ));
    if let Some(scan) = scan {
        if scan.projects.is_empty() {
            report.push_str(tr(
                "No WebForms projects detected.\n",
                "未检测到 WebForms 项目。\n",
            ));
        }
        for project in &scan.projects {
            let framework = project
                .target_framework
                .as_deref()
                .unwrap_or(tr("Framework unknown", "目标框架未知"));
            let bitness = match project.use_64_bit_iis_express {
                Some(true) => "x64",
                Some(false) => "x86",
                None => tr("x86 (default)", "x86（默认）"),
            };
            writeln!(report, "- **{}** — {framework}, {bitness}", project.name).unwrap();
            if let Some(version) = project.target_framework.as_deref()
                && !framework_installed(env, version)
            {
                let package = format!(
                    "Microsoft.NETFramework.ReferenceAssemblies.net{}",
                    version.trim_start_matches(['v', 'V']).replace('.', "")
                );
                if chinese {
                    writeln!(report, "  - 缺少 {version} 引用程序集。请安装对应的目标框架包，或为项目添加 {package}。").unwrap();
                } else {
                    writeln!(report, "  - Missing {version} reference assemblies. Install the {version} Targeting Pack or add {package} to this project.").unwrap();
                }
            }
            let architecture = usize::from(project.use_64_bit_iis_express == Some(true));
            if iis[architecture].is_none() {
                let bitness = ["x86", "x64"][architecture];
                if chinese {
                    writeln!(report, "  - 缺少 IIS Express {bitness}。请安装对应位数，或调整项目的 IIS Express 位数设置。").unwrap();
                } else {
                    writeln!(report, "  - Required IIS Express {bitness} executable is missing. Install IIS Express with this architecture or change the project IIS Express bitness.").unwrap();
                }
            }
            if let Some(warning) = &project.before_build_warning {
                let warning = if chinese {
                    "BeforeBuild 可能改写 Web.config。可使用安全编译跳过该步骤。"
                } else {
                    warning
                };
                writeln!(report, "  - {warning}").unwrap();
            }
        }
        let sites_label = tr("IIS Express sites detected", "检测到的 IIS Express 站点");
        writeln!(report, "\n{sites_label} — {}", scan.sites.len()).unwrap();
        for site in &scan.sites {
            if let Some(warning) = &site.mismatch_warning {
                let warning = if chinese {
                    format!(
                        "站点物理路径 `{}` 与项目目录不一致。请检查站点路径或使用「直接目录 + 端口」。",
                        site.physical_path
                    )
                } else {
                    warning.clone()
                };
                writeln!(
                    report,
                    "- **{}** (`{}`) — {warning}",
                    site.name, site.config_path
                )
                .unwrap();
            }
        }
    } else {
        report.push_str(tr(
            "Open a workspace to audit projects and `applicationhost.config` paths.\n",
            "请打开工作区以检查项目和 `applicationhost.config` 路径。\n",
        ));
    }

    let iis_count = iis.iter().flatten().count();
    let workspace = scan.map_or_else(
        || tr("no workspace", "未打开工作区").into(),
        |scan| {
            let (solutions, projects, sites) = (scan.solutions.len(), scan.projects.len(), scan.sites.len());
            if chinese {
                format!("{solutions} 个解决方案、{projects} 个 WebForms 项目、{sites} 个 IIS Express 站点")
            } else {
                format!("{solutions} solution(s), {projects} WebForms project(s), {sites} IIS Express site(s)")
            }
        },
    );
    let (msbuilds, packs) = (builds.len(), frameworks.len());
    let summary = if chinese {
        format!(
            "{title} — {msbuilds} 套 MSBuild、{iis_count}/2 个 IIS Express 可执行文件、{packs} 个 .NET Framework 目标框架包，{workspace}。\n"
        )
    } else {
        format!(
            "{title} — {msbuilds} MSBuild installation(s), {iis_count}/2 IIS Express executables, {packs} .NET Framework targeting pack(s), {workspace}.\n"
        )
    };
    (
        ContentTab {
            key: "webforms-health".into(),
            title: title.into(),
            file_name: Some("webforms-health.md".into()),
            language: Some("markdown".into()),
            content: report,
            read_only: true,
            actions: vec![],
        },
        summary,
    )
}

fn processes(project: Option<&Project>) -> Result<Value, Error> {
    let mut value = cli_json(project, &["ps", "--json"])?;
    if !value.is_array() {
        return Err(Error::Failed(
            "netfxdbg ps did not return a process list.".into(),
        ));
    }
    sort_processes(value.as_array_mut().unwrap());
    Ok(value)
}

pub fn sort_processes(rows: &mut [Value]) {
    let key = |row: &Value| {
        let name = row["name"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let priority = match name.trim_end_matches(".exe") {
            "iisexpress" => 0,
            "w3wp" => 1,
            _ => 2,
        };
        (
            priority,
            row["site"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase(),
            name,
            row["pid"].as_u64().unwrap_or_default(),
        )
    };
    rows.sort_by_cached_key(key);
}

pub fn framework_installed(env: &Value, version: &str) -> bool {
    env["frameworks"]
        .as_array()
        .filter(|versions| !versions.is_empty())
        .or_else(|| env["referenceAssemblies"].as_array())
        .into_iter()
        .flatten()
        .any(|entry| {
            let installed = entry
                .as_str()
                .or_else(|| entry["version"].as_str())
                .unwrap_or_default();
            installed
                .trim_start_matches(['v', 'V'])
                .eq_ignore_ascii_case(version.trim_start_matches(['v', 'V']))
        })
}

pub fn roslyn_readiness(env: &Value) -> (bool, bool) {
    (
        env["roslyn"]["buildHostNet472Found"].as_bool() == Some(true),
        env["roslyn"]["dotnetSdks"].as_array().is_some_and(|sdks| {
            sdks.iter().any(|sdk| {
                sdk.as_str()
                    .is_some_and(|version| version.starts_with("10."))
            })
        }),
    )
}

pub fn attach(
    plugin: &mut WebFormsPlugin,
    project: Option<&Project>,
    pid: Option<u64>,
) -> Result<(), Error> {
    let valid_pid = |pid: u64| (1..=u64::from(u32::MAX)).contains(&pid);
    if pid.is_some_and(|pid| !valid_pid(pid)) {
        return Err(Error::Failed("Invalid process ID.".into()));
    }
    ensure_debugger_version(plugin, project)?;
    let rows = {
        let task = host::begin_task("Discovering IIS Express processes…", true);
        task.report(0, None, Some("Listing processes…"));
        processes(project)?
    };
    let rows: Vec<_> = rows
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| Some((row["pid"].as_u64().filter(|&pid| valid_pid(pid))?, row)))
        .collect();
    if rows.is_empty() {
        return Err(Error::Failed(
            "No attachable processes found. Start IIS Express or an IIS site, then refresh the process list.".into(),
        ));
    }
    let pid = match pid {
        Some(pid) => pid,
        None => {
            let items: Vec<_> = rows
                .iter()
                .map(|(pid, row)| {
                    let mut details: Vec<_> = ["bitness", "site", "appPool"]
                        .into_iter()
                        .filter_map(|key| row[key].as_str().filter(|value| !value.is_empty()))
                        .collect();
                    if row["isElevatedRequired"].as_bool() == Some(true) {
                        details.push("[Admin required]");
                    }
                    PickItem::new(
                        &pid.to_string(),
                        &format!("{} ({pid})", row["name"].as_str().unwrap_or("Process")),
                    )
                    .description(&details.join(" · "))
                })
                .collect();
            host::pick("Attach to IIS Express / w3wp.exe", &items)?
                .ok_or(Error::Cancelled)?
                .parse::<u64>()
                .ok()
                .filter(|&pid| valid_pid(pid))
                .ok_or_else(|| Error::Failed("Invalid process ID.".into()))?
        }
    };
    let metadata = rows
        .iter()
        .find(|(candidate, _)| *candidate == pid)
        .map(|(_, row)| *row)
        .ok_or_else(|| {
            Error::NotFound(format!(
                "PID {pid} is no longer listed. Refresh the process list."
            ))
        })?;
    let field = |key: &str| metadata[key].as_str().filter(|value| !value.is_empty());
    let name = field("name").unwrap_or("Unknown process");
    let bitness = field("bitness").unwrap_or("Unknown");
    if metadata["isElevatedRequired"].as_bool() == Some(true) {
        let app_pool = field("appPool").unwrap_or("Unknown");
        let instructions = format!(
            "Restart OpenIDEA as Administrator, then retry attaching to w3wp.exe (PID {pid}, AppPool {app_pool})."
        );
        let mut guidance = format!(
            "{instructions}\nProcess: {name}\nBitness: {bitness}\nSite: {}\n",
            field("site").unwrap_or("Unknown")
        );
        if let Some(command_line) = field("commandLine") {
            writeln!(guidance, "Command line: {command_line}").unwrap();
        }
        let _ = host::output_append("WebForms", &guidance);
        host::notify(
            NotificationLevel::Warning,
            "Administrator Required",
            &instructions,
        );
        return Ok(());
    }
    let args = run_config::attach_args(pid);
    match host::start_run("netfx-attach", &args[1..], true) {
        Ok(_) => host::notify(
            NotificationLevel::Info,
            "Attach to Process",
            &format!("Attaching netfxdbg debugger to {name} (PID {pid}, {bitness})…"),
        ),
        Err(Error::NotFound(_)) => {
            let root = project.map(Project::root).transpose()?.unwrap_or_default();
            let key = format!("attach-config:{}:{pid}", normalize_windows_path(&root));
            let draft = RunConfigDraft {
                id: host::storage::get(&key)?,
                type_id: "iis-express".into(),
                name: format!("Attach PID {pid} ({name})"),
                command: Some("netfxdbg".into()),
                args,
                params: vec![
                    ("launchMode".into(), "attach".into()),
                    ("attachPid".into(), pid.to_string()),
                    ("buildMode".into(), "none".into()),
                ],
                ..Default::default()
            };
            let id = host::upsert_run_configuration(&draft)?;
            host::storage::set(&key, &id)?;
            host::open_edit_configurations(Some(&id))?;
            host::notify(
                NotificationLevel::Info,
                "Attach to Process",
                &format!("Click Debug in the saved configuration to attach to {name} (PID {pid})."),
            );
        }
        Err(error) => return Err(error),
    }
    Ok(())
}

pub fn site_key(site: &AppHostSite) -> String {
    format!("site:{}|{}", site.config_path, site.name)
}

impl Views for WebFormsPlugin {
    fn render(
        &mut self,
        view: &str,
        _viewport: Option<Viewport>,
        ctx: &Invocation,
    ) -> Result<View, Error> {
        if view == solution_view::ID {
            let open = Button::new(
                "open-entry",
                if is_chinese_locale() {
                    "打开 .NET 解决方案或项目…"
                } else {
                    "Open .NET Solution or Project…"
                },
            )
            .icon("folder");
            let Some(project) = ctx.project() else {
                let message = if is_chinese_locale() {
                    "选择 .sln、.slnx 或 .csproj 文件以开始。"
                } else {
                    "Select a .sln, .slnx or .csproj file to get started."
                };
                return Ok(View::message(message).button(open));
            };
            let root = project.root()?;
            let entry = solution_view::saved_entry(&project, &root)?;
            return Ok(self
                .solution_view(&root)
                .render_for_entry(&project, entry.as_deref())
                .button(open));
        }
        if view != SERVICES {
            return Ok(View::message(
                "Open the WebForms panel to view workspace data.",
            ));
        }
        let scan = ctx
            .project()
            .map(|project| self.scan(&project, false))
            .transpose()?
            .unwrap_or_default();
        let mut tree = vec![TreeItem::new("projects", "WebForms Projects").expandable(true)];
        tree.extend(scan.projects.iter().map(|project| {
            TreeItem::new(&format!("project:{}", project.project_path), &project.name)
                .parent("projects")
                .detail(&format!(
                    "{} · {}",
                    project
                        .target_framework
                        .as_deref()
                        .unwrap_or(".NET Framework"),
                    if project.use_64_bit_iis_express == Some(true) {
                        "x64"
                    } else {
                        "x86"
                    }
                ))
        }));
        tree.push(TreeItem::new("sites", "IIS Express Sites").expandable(true));
        tree.extend(scan.sites.iter().map(|site| {
            TreeItem::new(&site_key(site), &site.name)
                .parent("sites")
                .detail(
                    site.mismatch_warning
                        .as_deref()
                        .unwrap_or(&site.physical_path),
                )
        }));
        tree.push(TreeItem::new("running", "Running Sites").expandable(true));
        tree.extend(
            self.running
                .iter()
                .filter(|(_, run)| run.root == scan.project_root)
                .map(|(id, run)| {
                    TreeItem::new(&format!("running:{id}"), &run.name)
                        .parent("running")
                        .detail(run.url.as_deref().unwrap_or("Running"))
                }),
        );
        Ok(View::new(Body::Tree(tree))
            .button(Button::new("refresh", "Refresh").icon("refresh"))
            .button(Button::new("scan", "Scan"))
            .button(Button::new("health", "Health Check")))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        let project = ctx.project();
        match (view, event) {
            (solution_view::ID, ViewEvent::Button(button)) if button == "open-entry" => {
                match self.open_dotnet_workspace(project.as_ref(), None) {
                    Err(Error::Cancelled) => Ok(()),
                    result => result,
                }
            }
            (solution_view::ID, ViewEvent::Button(button)) if button == "refresh" => {
                if let Some(project) = project {
                    self.solution_view(&project.root()?).invalidate_entries();
                }
                host::refresh_view(solution_view::ID);
                Ok(())
            }
            (solution_view::ID, event) => {
                let Some(project) = project else {
                    return Ok(());
                };
                let expanded = matches!(&event, ViewEvent::Expand(_));
                match event {
                    ViewEvent::Expand(key) | ViewEvent::Collapse(key) => {
                        let root = project.root()?;
                        // The host can deliver a click from the old tree before the new instance renders.
                        self.solution_view(&root)
                            .update_expansion(&root, key, expanded);
                        host::refresh_view(solution_view::ID);
                    }
                    ViewEvent::Activate(key) => {
                        let state = self.solution_view(&project.root()?);
                        let result = match state.candidate(&project, &key) {
                            Ok(Some(path)) => {
                                return self.open_dotnet_workspace(Some(&project), Some(path));
                            }
                            Ok(None) => state.activate(&project, &key),
                            Err(error) => Err(error),
                        };
                        if let Err(error) = result {
                            host::confirm(
                                "Could not open solution item",
                                &format!(
                                    "{error}\n\nCheck the file and workspace location, then refresh Solution Explorer."
                                ),
                            )?;
                        }
                    }
                    _ => {}
                }
                Ok(())
            }
            ("iis-express", ViewEvent::Message(raw)) => {
                let message = parse_message(&raw)?;
                if message["type"] != "request-context" {
                    return Ok(());
                }
                let task = host::begin_task("Loading IIS Express context…", true);
                let requested = message["projectRoot"].as_str();
                if message["type"] == "detect-lan-addresses" {
                    let Some(request_id) = message["requestId"].as_str().filter(|id| id.len() <= 64) else {
                        return Ok(());
                    };
                    let result = match crate::lan_launch::detect_addresses(project.as_ref()) {
                        Ok(addresses) => json!({"addresses": addresses.into_iter()
                            .filter(|entry| !entry.address.is_link_local()).collect::<Vec<_>>()}),
                        Err(Error::Denied(_)) => json!({"error": "permission"}),
                        Err(_) => json!({"error": "unavailable"}),
                    };
                    return post(view, &json!({"type": "lan-addresses", "requestId": request_id, "result": result}));
                }
                let matching = project
                    .filter(|project| {
                        requested.is_none_or(|root| {
                            project.root().is_ok_and(|actual| {
                                normalize_windows_path(&actual) == normalize_windows_path(root)
                            })
                        })
                    })
                    .or_else(|| requested.and_then(host::project_of));
                let scan = matching
                    .as_ref()
                    .map(|project| self.scan_with_task(project, false, Some(&task)))
                    .transpose()?
                    .unwrap_or_default();
                task.report(0, None, Some("Checking WebForms environment…"));
                let env = match health(self, matching.as_ref(), false) {
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    result => result.unwrap_or_else(|_| json!({})),
                };
                post(
                    view,
                    &json!({"type": "context", "projectRoot": requested, "projects": scan.projects,
                    "sites": scan.sites, "env": env, "locale": host::locale()}),
                )
            }
            (PANEL, ViewEvent::Message(raw)) => {
                panel(self, project.as_ref(), &parse_message(&raw)?)
            }
            (SERVICES, ViewEvent::Button(button)) => match button.as_str() {
                "refresh" | "scan" => self.rescan_services(project.as_ref()),
                "health" => health_command(self, project.as_ref()),
                _ => Ok(()),
            },
            (SERVICES, ViewEvent::Select(key)) => {
                if let Some(project) = &project {
                    self.selections.insert(project.root()?, key);
                }
                Ok(())
            }
            (SERVICES, ViewEvent::Activate(key)) => {
                if let Some(project) = &project {
                    self.selections.insert(project.root()?, key.clone());
                }
                if let Some(path) = key.strip_prefix("project:") {
                    return host::open_editor(path, None);
                }
                self.selected_url(&key, project.as_ref())?
                    .map_or(Ok(()), |url| host::open_url(&url))
            }
            _ => Ok(()),
        }
    }
}

impl Details for WebFormsPlugin {
    fn detail(&mut self, view: &str, key: &str, ctx: &Invocation) -> Result<Vec<Tab>, Error> {
        if view != SERVICES {
            return Ok(Vec::new());
        }
        let scan = ctx
            .project()
            .map(|project| self.scan(&project, false))
            .transpose()?
            .unwrap_or_default();
        let overview = |text| Tab::new("overview", "Overview", Pane::Text(text));
        let command = |text| Tab::new("command", "Command", Pane::Text(text));
        if let Some(web) = scan
            .projects
            .iter()
            .find(|web| key.strip_prefix("project:") == Some(web.project_path.as_str()))
        {
            let mut text = format!(
                "{}\n{}\n{}",
                web.name,
                web.project_path,
                web.target_framework.as_deref().unwrap_or(".NET Framework")
            );
            if let Some(warning) = &web.before_build_warning {
                text.push_str(&format!("\n{warning}"));
            }
            return Ok(vec![
                overview(text),
                command(format!(
                    "netfxdbg build --project {:?} --mode safe --config Debug",
                    web.project_path
                )),
            ]);
        }
        if let Some(site) = scan.sites.iter().find(|site| site_key(site) == key) {
            let bindings = site
                .bindings
                .iter()
                .map(|binding| format!("{} {}", binding.protocol, binding.binding_information))
                .collect::<Vec<_>>()
                .join("\n");
            let overview_text = format!(
                "{}\n{}\n{}",
                site.name,
                site.physical_path,
                site.mismatch_warning.as_deref().unwrap_or_default()
            );
            return Ok(vec![
                overview(overview_text),
                Tab::new(
                    "bindings",
                    "Bindings / Config",
                    Pane::Text(format!("{}\n{bindings}", site.config_path)),
                ),
                command(format!(
                    "netfxdbg run --bitness <x86|x64> --config {:?} --site {:?} --clr v4.0",
                    site.config_path, site.name
                )),
            ]);
        }
        if let Some(run) = key
            .strip_prefix("running:")
            .and_then(|id| self.running.get(id))
            .filter(|run| run.root == scan.project_root)
        {
            let args = run
                .args
                .iter()
                .map(|arg| {
                    if arg.contains(char::is_whitespace) {
                        format!("{arg:?}")
                    } else {
                        arg.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            return Ok(vec![
                overview(format!(
                    "{}\n{}",
                    run.name,
                    run.url.as_deref().unwrap_or("Running")
                )),
                command(format!("netfxdbg {args}")),
            ]);
        }
        Ok(vec![Tab::new(
            "overview",
            "Overview",
            Pane::Message("Select a WebForms project, site, or running session.".into()),
        )])
    }
}

fn parse_message(raw: &str) -> Result<Value, Error> {
    serde_json::from_str(raw)
        .map_err(|error| Error::Failed(format!("Invalid WebForms view message: {error}")))
}

fn post(view: &str, value: &Value) -> Result<(), Error> {
    host::post_view_message(view, &value.to_string())
}

pub fn post_scan(scan: &WorkspaceScan) -> Result<(), Error> {
    post(
        PANEL,
        &json!({"type": "panel-state", "projects": scan.projects, "sites": scan.sites, "locale": host::locale()}),
    )
}

pub fn scan_workspace(plugin: &mut WebFormsPlugin, project: &Project) -> Result<(), Error> {
    let task = host::begin_task("Scanning WebForms projects…", true);
    let scan = plugin.scan_with_task(project, true, Some(&task))?;
    plugin.refresh_services();
    post_scan(&scan)
}

fn panel(
    plugin: &mut WebFormsPlugin,
    project: Option<&Project>,
    message: &Value,
) -> Result<(), Error> {
    let action = message["type"].as_str().unwrap_or_default();
    let result = (|| -> Result<(), Error> {
        match action {
            "panel-init" => {
                let task = host::begin_task("Loading WebForms panel…", true);
                let scan = project
                    .map(|project| plugin.scan_with_task(project, false, Some(&task)))
                    .transpose()?
                    .unwrap_or_default();
                task.report(0, None, Some("Checking WebForms environment…"));
                let env = match health(plugin, project, false) {
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    result => Some(
                        result.unwrap_or_else(|error| json!({"debuggerError": error.to_string()})),
                    ),
                };
                task.report(1, None, Some("Listing processes…"));
                let processes = match processes(project) {
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    result => result.unwrap_or_else(|_| json!([])),
                };
                post(
                    PANEL,
                    &json!({"type": "panel-state", "projects": scan.projects, "sites": scan.sites,
                    "locale": host::locale(), "processes": processes, "env": env}),
                )
            }
            "scan-workspace" => scan_workspace(
                plugin,
                project
                    .ok_or_else(|| Error::NotFound("Open a WebForms workspace first.".into()))?,
            ),
            "edit-run-configs" => host::open_edit_configurations(None),
            "refresh-ps" => {
                let _task = host::begin_task("Discovering IIS Express processes…", true);
                post(
                    PANEL,
                    &json!({"type": "panel-state", "processes": processes(project)?}),
                )
            }
            "health-check" => health_command(plugin, project),
            "build" | "open-file" => {
                let project = project
                    .ok_or_else(|| Error::NotFound("Open a WebForms workspace first.".into()))?;
                let task = (action == "build")
                    .then(|| host::begin_task("Preparing WebForms build…", true));
                let scan = plugin.scan_with_task(project, false, task.as_ref())?;
                let path = message[if action == "open-file" {
                    "path"
                } else {
                    "projectPath"
                }]
                .as_str()
                .ok_or_else(|| Error::NotFound("No project path was supplied.".into()))?;
                let web = scan
                    .projects
                    .iter()
                    .find(|web| {
                        normalize_windows_path(&web.project_path) == normalize_windows_path(path)
                    })
                    .ok_or_else(|| {
                        Error::Failed(
                            "Scan the workspace and select a discovered WebForms project.".into(),
                        )
                    })?;
                match action {
                    "build" => run_config::build_project_with_task(
                        plugin,
                        project,
                        &scan,
                        &web.project_path,
                        message["mode"].as_str().unwrap_or("safe"),
                        task.as_ref(),
                    ),
                    _ => host::open_editor(&web.project_path, None),
                }
            }
            "build-solution" => plugin.build_solution(
                project
                    .ok_or_else(|| Error::NotFound("Open a WebForms workspace first.".into()))?,
                None,
            ),
            "attach-pid" => attach(
                plugin,
                project,
                Some(
                    message["pid"]
                        .as_u64()
                        .ok_or_else(|| Error::NotFound("No process ID was supplied.".into()))?,
                ),
            ),
            _ => Err(Error::Failed(format!("Unknown WebForms action: {action}"))),
        }
    })();
    if result.is_ok()
        && matches!(
            action,
            "panel-init" | "scan-workspace" | "refresh-ps" | "health-check"
        )
    {
        return result;
    }
    let mut reply = json!({"type": "panel-result", "action": action, "ok": result.is_ok()});
    if let Err(error) = result {
        if action == "panel-init" {
            return post(
                PANEL,
                &json!({"type": "panel-state", "error": error.to_string()}),
            );
        }
        reply["error"] = json!(error.to_string());
    }
    for key in ["projectPath", "path", "mode", "pid"] {
        if let Some(value) = message.get(key) {
            reply[key] = value.clone();
        }
    }
    post(PANEL, &reply)
}
