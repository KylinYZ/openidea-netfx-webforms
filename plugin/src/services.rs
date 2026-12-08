use crate::WebFormsPlugin;
use crate::run_config;
use crate::scanner::{AppHostSite, WorkspaceScan, normalize_windows_path, url_port};
use openidea_plugin::details::{Details, Pane, Tab};
use openidea_plugin::host::{self, Command, Project};
use openidea_plugin::views::{Body, Button, TreeItem, View, ViewEvent, Viewport, Views};
use openidea_plugin::{
    ConsoleLinkRule, ConsoleRule, ContentTab, Error, Invocation, NotificationAction, NotificationLevel, PickItem,
    RunConfigDraft, StatusItem,
};
use serde_json::{Value, json};
use std::fmt::Write;

pub const SERVICES: &str = "iis-express-services";
pub const PANEL: &str = "webforms-panel";
pub const RELEASES_URL: &str = "https://github.com/KylinYZ/openidea-netfx-webforms/releases";
pub const MIN_NETFXDBG_VERSION: (u32, u32, u32) = (0, 4, 0);
pub type DebuggerVersion = Result<(u32, u32, u32), String>;

pub fn parse_debugger_version(output: &str) -> Option<(u32, u32, u32)> {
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

pub fn check_debugger_version(output: Option<&str>) -> DebuggerVersion {
    match output.and_then(parse_debugger_version) {
        Some(version) if version >= MIN_NETFXDBG_VERSION => Ok(version),
        Some((major, minor, patch)) => Err(format!("netfxdbg {major}.{minor}.{patch} requires an upgrade to 0.4.0 or later.")),
        None => Err("netfxdbg is missing, failed, or returned an invalid version. Install netfxdbg 0.4.0 or later.".into()),
    }
}

pub fn ensure_debugger_version(plugin: &mut WebFormsPlugin, project: Option<&Project>) -> Result<(), Error> {
    if plugin.debugger_version.is_none() {
        let output = match host::run_command(&Command::new("netfxdbg").args(["--version"]), project, None) {
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            result => result.ok().filter(|output| output.status == Some(0)),
        };
        let result = check_debugger_version(output.as_ref().map(|output| output.stdout.as_str()));
        if let Err(error) = &result {
            let guidance = format!("{error}\nRun debugger/scripts/install-local.ps1 or download {RELEASES_URL}, then restart OpenIDEA.\n");
            let _ = host::output_append("WebForms", &guidance);
            let _ = host::output_reveal("WebForms");
            let _ = host::notify_with_actions(
                NotificationLevel::Warning,
                "netfxdbg update required",
                &guidance,
                &[
                    NotificationAction::new("查看升级说明", "debugger-upgrade-guide"),
                    NotificationAction::new("打开面板", "open-panel"),
                ],
            );
        }
        plugin.debugger_version = Some(result);
    }
    plugin.debugger_version.as_ref().unwrap().as_ref().map(|_| ()).map_err(|message| Error::Failed(message.clone()))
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
    if let Some(Ok((major, minor, patch))) = plugin.debugger_version {
        object.insert("netfxdbgVersion".into(), json!(format!("{major}.{minor}.{patch}")));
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
    let mut report = String::from("# WebForms Health Check\n\n## Visual Studio MSBuild\n\n");
    let builds: Vec<_> = env["msbuilds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| tool_label(entry).map(|label| (entry, label)))
        .collect();
    if builds.is_empty() {
        report.push_str("Install Visual Studio or Build Tools with MSBuild and the Web development build tools.\n");
    }
    for (entry, label) in &builds {
        let web_targets = match entry["hasWebTargets"].as_bool() {
            Some(true) => " (Web Application targets detected)",
            Some(false) => " (Web Application targets missing)",
            None => "",
        };
        writeln!(report, "- {label}{web_targets}").unwrap();
    }
    if !env["msbuilds"].as_array().is_some_and(|builds| builds.iter().any(|build| build["hasWebTargets"] == true)) {
        report.push_str("\nIn Visual Studio Installer, select the ASP.NET and web development workload (ASP.NET 和 Web 开发) to install Microsoft.WebApplication.targets.\n");
    }

    report.push_str("\n## IIS Express\n\n");
    let iis = [
        tool_label(&env["iisExpressX86"]).or_else(|| tool_label(&env["iisExpress"]["x86"])),
        tool_label(&env["iisExpressX64"]).or_else(|| tool_label(&env["iisExpress"]["x64"])),
    ];
    for (bitness, executable) in ["x86", "x64"].into_iter().zip(&iis) {
        let status = executable.as_deref().unwrap_or("Executable not detected");
        writeln!(report, "- **{bitness}** — {status}").unwrap();
    }

    report.push_str("\n## .NET Framework 4.x Reference Assemblies\n\n");
    let frameworks: Vec<_> = env["referenceAssemblies"]
        .as_array()
        .or_else(|| env["frameworks"].as_array())
        .into_iter()
        .flatten()
        .filter_map(tool_label)
        .collect();
    let detected = if frameworks.is_empty() {
        "None detected. Install the targeting packs required by the project.".into()
    } else {
        frameworks.join(", ")
    };
    writeln!(report, "Detected versions — {detected}\n").unwrap();
    for version in ["v4.5", "v4.8"] {
        let status = if frameworks
            .iter()
            .any(|value| value.eq_ignore_ascii_case(version))
        {
            "Detected"
        } else {
            "Not detected"
        };
        writeln!(report, "- **{version}** — {status}").unwrap();
    }

    report.push_str(concat!(
        "\n## Roslyn Language Server & `.sln` Readiness\n\n",
        "OpenIDEA's built-in `roslyn-language-server` uses `BuildHost-net472` for legacy ",
        "`.NET Framework` `.csproj` and `.sln` files. Install a .NET SDK and Visual Studio ",
        "MSBuild with the required targeting packs. OpenIDEA auto-loads a `.sln` in the ",
        "workspace. This report checks discovery and prerequisites reported by netfxdbg. ",
        "Roslyn startup and solution loading are not probed.\n\n",
    ));
    let (build_host, sdk10) = roslyn_readiness(env);
    writeln!(report, "- **BuildHost-net472** — {}", if build_host { "Detected" } else { "Not detected" }).unwrap();
    writeln!(report, "- **.NET 10 SDK** — {}", if sdk10 { "Detected" } else { "Not detected" }).unwrap();
    if !build_host || !sdk10 {
        report.push_str("In OpenIDEA, open Settings → Languages and frameworks → Language servers (设置 → 语言和框架 → 语言服务器), install Roslyn, and install the .NET 10 SDK.\n");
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
        Some(_) => report.push_str("No `.sln` files detected in the workspace.\n"),
        None => report.push_str("Open a workspace to check for `.sln` files.\n"),
    }

    report.push_str("\n## Workspace WebForms Audit\n\n");
    if let Some(scan) = scan {
        if scan.projects.is_empty() {
            report.push_str("No WebForms projects detected.\n");
        }
        for project in &scan.projects {
            let framework = project
                .target_framework
                .as_deref()
                .unwrap_or("Framework unknown");
            let bitness = match project.use_64_bit_iis_express {
                Some(true) => "x64",
                Some(false) => "x86",
                None => "x86 (default)",
            };
            writeln!(report, "- **{}** — {framework}, {bitness}", project.name).unwrap();
            if let Some(version) = project.target_framework.as_deref()
                && !framework_installed(env, version)
            {
                writeln!(report, "  - Missing {version} reference assemblies. Install the {version} Targeting Pack or add Microsoft.NETFramework.ReferenceAssemblies.net{} to this project.", version.trim_start_matches(['v', 'V']).replace('.', "")).unwrap();
            }
            let architecture = usize::from(project.use_64_bit_iis_express == Some(true));
            if iis[architecture].is_none() {
                writeln!(report, "  - Required IIS Express {} executable is missing. Install IIS Express with this architecture or change the project IIS Express bitness.", ["x86", "x64"][architecture]).unwrap();
            }
            if let Some(warning) = &project.before_build_warning {
                writeln!(report, "  - {warning}").unwrap();
            }
        }
        writeln!(
            report,
            "\nIIS Express sites detected — {}",
            scan.sites.len()
        )
        .unwrap();
        for site in &scan.sites {
            if let Some(warning) = &site.mismatch_warning {
                writeln!(
                    report,
                    "- **{}** (`{}`) — {warning}",
                    site.name, site.config_path
                )
                .unwrap();
            }
        }
    } else {
        report.push_str("Open a workspace to audit projects and `applicationhost.config` paths.\n");
    }

    let iis_count = iis.iter().flatten().count();
    let workspace = scan.map_or_else(
        || "no workspace".into(),
        |scan| {
            format!(
                "{} solution(s), {} WebForms project(s), {} IIS Express site(s)",
                scan.solutions.len(),
                scan.projects.len(),
                scan.sites.len()
            )
        },
    );
    let summary = format!(
        "WebForms Health Check — {} MSBuild installation(s), {iis_count}/2 IIS Express executables, {} .NET Framework targeting pack(s), {workspace}.\n",
        builds.len(),
        frameworks.len(),
    );
    (
        ContentTab {
            key: "webforms-health".into(),
            title: "WebForms Health Check".into(),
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
        let name = row["name"].as_str().unwrap_or_default().to_ascii_lowercase();
        let priority = match name.trim_end_matches(".exe") {
            "iisexpress" => 0,
            "w3wp" => 1,
            _ => 2,
        };
        (priority, row["site"].as_str().unwrap_or_default().to_ascii_lowercase(), name, row["pid"].as_u64().unwrap_or_default())
    };
    rows.sort_by_cached_key(key);
}

pub fn framework_installed(env: &Value, version: &str) -> bool {
    env["frameworks"].as_array().filter(|versions| !versions.is_empty()).or_else(|| env["referenceAssemblies"].as_array()).into_iter().flatten().any(|entry| {
        let installed = entry.as_str().or_else(|| entry["version"].as_str()).unwrap_or_default();
        installed.trim_start_matches(['v', 'V']).eq_ignore_ascii_case(version.trim_start_matches(['v', 'V']))
    })
}

pub fn roslyn_readiness(env: &Value) -> (bool, bool) {
    (
        env["roslyn"]["buildHostNet472Found"].as_bool() == Some(true),
        env["roslyn"]["dotnetSdks"].as_array().is_some_and(|sdks| {
            sdks.iter().any(|sdk| sdk.as_str().is_some_and(|version| version.starts_with("10.")))
        }),
    )
}

pub fn attach(plugin: &mut WebFormsPlugin, project: Option<&Project>, pid: Option<u64>) -> Result<(), Error> {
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
                    let mut details: Vec<_> = ["bitness", "site", "appPool"].into_iter()
                        .filter_map(|key| row[key].as_str().filter(|value| !value.is_empty())).collect();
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
        .ok_or_else(|| Error::NotFound(format!("PID {pid} is no longer listed. Refresh the process list.")))?;
    let field = |key: &str| metadata[key].as_str().filter(|value| !value.is_empty());
    let name = field("name").unwrap_or("Unknown process");
    let bitness = field("bitness").unwrap_or("Unknown");
    if metadata["isElevatedRequired"].as_bool() == Some(true) {
        let app_pool = field("appPool").unwrap_or("Unknown");
        let instructions = format!("Restart OpenIDEA as Administrator, then retry attaching to w3wp.exe (PID {pid}, AppPool {app_pool}).");
        let mut guidance = format!("{instructions}\nProcess: {name}\nBitness: {bitness}\nSite: {}\n", field("site").unwrap_or("Unknown"));
        if let Some(command_line) = field("commandLine") {
            writeln!(guidance, "Command line: {command_line}").unwrap();
        }
        let _ = host::output_append("WebForms", &guidance);
        host::notify(NotificationLevel::Warning, "Administrator Required", &instructions);
        return Ok(());
    }
    let args = run_config::attach_args(pid);
    match host::start_run("netfx-attach", &args[1..], true) {
        Ok(_) => host::notify(NotificationLevel::Info, "Attach to Process",
            &format!("Attaching netfxdbg debugger to {name} (PID {pid}, {bitness})…")),
        Err(Error::NotFound(_)) => {
            let root = project.map(Project::root).transpose()?.unwrap_or_default();
            let key = format!("attach-config:{}:{pid}", normalize_windows_path(&root));
            let draft = RunConfigDraft {
                id: host::storage::get(&key)?,
                type_id: "iis-express".into(),
                name: format!("Attach PID {pid} ({name})"),
                command: Some("netfxdbg".into()),
                args,
                params: vec![("launchMode".into(), "attach".into()), ("attachPid".into(), pid.to_string()), ("buildMode".into(), "none".into())],
                ..Default::default()
            };
            let id = host::upsert_run_configuration(&draft)?;
            host::storage::set(&key, &id)?;
            host::open_edit_configurations(Some(&id))?;
            host::notify(NotificationLevel::Info, "Attach to Process", &format!("Click Debug in the saved configuration to attach to {name} (PID {pid})."));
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
            ("iis-express", ViewEvent::Message(raw)) => {
                let message = parse_message(&raw)?;
                if message["type"] != "request-context" {
                    return Ok(());
                }
                let task = host::begin_task("Loading IIS Express context…", true);
                let requested = message["projectRoot"].as_str();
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
                    result => Some(result.unwrap_or_else(|error| json!({"debuggerError": error.to_string()}))),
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
            "scan-workspace" => {
                let task = host::begin_task("Scanning WebForms projects…", true);
                let scan = plugin.scan_with_task(
                    project.ok_or_else(|| {
                        Error::NotFound("Open a WebForms workspace first.".into())
                    })?,
                    true,
                    Some(&task),
                )?;
                plugin.refresh_services();
                post_scan(&scan)
            }
            "refresh-ps" => {
                let _task = host::begin_task("Discovering IIS Express processes…", true);
                post(
                    PANEL,
                    &json!({"type": "panel-state", "processes": processes(project)?}),
                )
            }
            "health-check" => health_command(plugin, project),
            "upsert-config" | "build" | "open-file" => {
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
                    "upsert-config" => {
                        run_config::upsert(web)?;
                        Ok(())
                    }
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
                project.ok_or_else(|| Error::NotFound("Open a WebForms workspace first.".into()))?, None),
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

pub fn report_browser_error(error: &Error) {
    host::notify(
        NotificationLevel::Warning,
        "Could not open the IIS Express site",
        &error.to_string(),
    );
}
