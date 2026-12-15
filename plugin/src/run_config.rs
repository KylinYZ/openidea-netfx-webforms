use crate::{WebFormsPlugin, lan_launch};
use crate::scanner::{
    WebFormsProject, WorkspaceScan, directory, join_path, normalize_windows_path,
};
use openidea_plugin::host::{self, Command, Project, Task};
use openidea_plugin::{Error, Invocation, NotificationLevel};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const CHANNEL: &str = "WebForms";
type Params = BTreeMap<String, String>;

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RunConfigSnapshot {
    pub id: Option<String>,
    pub name: Option<String>,
    pub kind: Option<String>,
    pub type_id: Option<String>,
    pub command: Option<String>,
    pub args: Option<Vec<String>>,
    pub cwd: Option<String>,
    pub env: Option<Value>,
    pub params: Option<BTreeMap<String, Value>>,
    pub debug_adapter: Option<String>,
    pub project_root: Option<String>,
    pub mode: Option<String>,
}

pub struct Defaults {
    build_mode: String,
    configuration: String,
    bitness: String,
    msbuild: String,
    browser: String,
}

impl Defaults {
    pub fn read() -> Self {
        Self {
            build_mode: host::setting_string("defaultBuildMode").unwrap_or_else(|| "safe".into()),
            configuration: host::setting_string("defaultConfiguration")
                .unwrap_or_else(|| "Debug".into()),
            bitness: host::setting_string("defaultBitness").unwrap_or_else(|| "auto".into()),
            msbuild: host::setting_string("msbuildPathOverride").unwrap_or_default(),
            browser: host::setting_bool("autoOpenBrowser")
                .unwrap_or(true)
                .to_string(),
        }
    }

    fn params(&self, web: Option<&WebFormsProject>) -> Params {
        [
            (
                "projectPath",
                web.map(|web| web.project_path.clone()).unwrap_or_default(),
            ),
            (
                "webDir",
                web.map(|web| web.web_dir.clone()).unwrap_or_default(),
            ),
            ("launchMode", "directory".into()),
            ("allowLan", "false".into()),
            ("lanAddress", String::new()),
            ("appHostConfig", String::new()),
            ("siteName", String::new()),
            (
                "port",
                web.and_then(|web| web.port)
                    .map(|port| port.to_string())
                    .unwrap_or_default(),
            ),
            ("clrVersion", "v4.0".into()),
            ("bitness", self.bitness.clone()),
            ("outputEncoding", "default".into()),
            ("buildMode", self.build_mode.clone()),
            ("configuration", self.configuration.clone()),
            ("msbuildPath", self.msbuild.clone()),
            ("openBrowser", self.browser.clone()),
            ("startPath", "/".into()),
        ]
        .into_iter()
        .map(|(key, value)| (key.into(), value))
        .collect()
    }
}

fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.trim().into()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        _ => None,
    }
}

fn path_value(params: &Params, key: &str) -> String {
    params.get(key).cloned().unwrap_or_default()
}

fn bitness(value: &str, web: Option<&WebFormsProject>) -> Result<&'static str, Error> {
    match value {
        "x86" => Ok("x86"),
        "x64" => Ok("x64"),
        "auto" => Ok(
            if web.and_then(|web| web.use_64_bit_iis_express) == Some(true) {
                "x64"
            } else {
                "x86"
            },
        ),
        _ => Err(Error::Failed(
            "Choose auto, x86, or x64 for IIS Express bitness.".into(),
        )),
    }
}

fn launch_args(params: &Params, resolved: &str, lan_config: Option<String>) -> Vec<String> {
    let mut args = vec!["run".into(), "--bitness".into(), resolved.into()];
    if let Some(config) = lan_config {
        args.extend(["--config".into(), config, "--site".into(), lan_launch::SITE.into()]);
    } else if params["launchMode"] == "applicationhost" {
        args.extend([
            "--config".into(),
            params["appHostConfig"].clone(),
            "--site".into(),
            params["siteName"].clone(),
        ]);
    } else {
        args.extend([
            "--path".into(),
            params["webDir"].clone(),
            "--port".into(),
            params["port"].clone(),
        ]);
    }
    args.extend(["--clr".into(), params["clrVersion"].clone()]);
    if params["outputEncoding"] != "default" {
        args.extend(["--output-encoding".into(), params["outputEncoding"].clone()]);
    }
    args
}

fn launch_url(base: Option<String>, start: &str) -> Option<String> {
    if crate::services::http_url(start) {
        return Some(start.into());
    }
    let base = base?;
    Some(format!(
        "{}/{}",
        base.trim_end_matches('/'),
        start.trim_start_matches('/')
    ))
}

pub fn prepare_run_config(
    plugin: &mut WebFormsPlugin,
    ctx: &Invocation,
    arg: Option<&str>,
) -> Result<Option<String>, Error> {
    let snapshot: RunConfigSnapshot = serde_json::from_str(arg.unwrap_or("{}"))
        .map_err(|error| Error::Failed(format!("Invalid run configuration: {error}")))?;
    let mut supplied: Params = snapshot
        .params
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(key, value)| Some((key, value_text(&value)?)))
        .collect();
    if supplied.get("launchMode").is_some_and(|mode| mode == "attach") {
        let pid = supplied.get("attachPid").and_then(|pid| pid.parse::<u32>().ok())
            .filter(|pid| *pid > 0)
            .ok_or_else(|| Error::Failed("Enter a valid process ID to attach.".into()))?;
        crate::services::ensure_debugger_version(plugin, ctx.project().as_ref())?;
        supplied.insert("buildMode".into(), "none".into());
        return Ok(Some(json!({"command": "netfxdbg", "args": attach_args(pid.into()),
            "debugAdapter": "netfxdbg", "params": supplied}).to_string()));
    }
    let task = host::begin_task("Preparing IIS Express launch…", true);
    let project = ctx
        .project()
        .or_else(|| snapshot.project_root.as_deref().and_then(host::project_of));
    let scan = project
        .as_ref()
        .map(|project| plugin.scan_with_task(project, false, Some(&task)))
        .transpose()?
        .unwrap_or_default();
    let selected_path = supplied
        .get("projectPath")
        .filter(|value| !value.is_empty())
        .map(|path| join_path(&scan.project_root, path));
    let web = if let Some(path) = &selected_path {
        scan.projects
            .iter()
            .find(|web| normalize_windows_path(&web.project_path) == normalize_windows_path(path))
    } else {
        (scan.projects.len() == 1).then(|| &scan.projects[0])
    };
    let mut params = Defaults::read().params(web);
    supplied.retain(|key, value| !value.is_empty() || !params.contains_key(key));
    params.extend(supplied);
    if let Some(path) = selected_path {
        params.insert("projectPath".into(), path);
    }
    if params["webDir"].is_empty() {
        let web_dir = directory(&params["projectPath"]);
        if !web_dir.is_empty() {
            params.insert("webDir".into(), web_dir.into());
        }
    }
    for key in ["webDir", "appHostConfig"] {
        if !params[key].is_empty() {
            params.insert(key.into(), join_path(&scan.project_root, &params[key]));
        }
    }
    let resolved = bitness(&params["bitness"], web)?;
    if params["clrVersion"] != "v4.0" {
        return Err(Error::Failed(
            "Choose CLR v4.0 for .NET Framework WebForms.".into(),
        ));
    }
    let mut lan = None;
    let base = match params["launchMode"].as_str() {
        "directory" => {
            if params["webDir"].is_empty() {
                return Err(Error::Failed("Enter the Web project directory.".into()));
            }
            let port = params["port"]
                .parse::<u16>()
                .ok()
                .filter(|port| *port > 0)
                .ok_or_else(|| {
                    Error::Failed(if crate::services::is_chinese_locale() {
                        "请编辑运行配置，在「直接目录 + 端口」中填写 1 到 65535 之间的端口。".into()
                    } else {
                        "Edit the run configuration and enter an IIS Express port from 1 to 65535 in Direct Directory + Port mode.".into()
                    })
                })?;
            if params["allowLan"] == "true" {
                let address = lan_launch::parse_address(&params["lanAddress"])
                    .inspect_err(lan_launch::report_config_failure)?;
                lan_launch::validate_current_address(project.as_ref(), address)
                    .inspect_err(lan_launch::report_config_failure)?;
                lan = Some((address, port));
            }
            Some(format!("http://localhost:{port}"))
        }
        "applicationhost" => {
            if params["appHostConfig"].is_empty() || params["siteName"].is_empty() {
                return Err(Error::Failed(
                    "Enter the applicationhost.config path and site name.".into(),
                ));
            }
            let site = scan.sites.iter().find(|site| {
                site.name.eq_ignore_ascii_case(&params["siteName"])
                    && normalize_windows_path(&site.config_path)
                        == normalize_windows_path(&params["appHostConfig"])
            });
            if let Some(warning) = site.and_then(|site| site.mismatch_warning.as_deref()) {
                host::notify(
                    NotificationLevel::Warning,
                    "IIS Express physical path",
                    warning,
                );
            }
            site.and_then(|site| site.bindings.iter().find_map(|binding| binding.url.clone()))
        }
        _ => {
            return Err(Error::Failed(
                "Choose directory or applicationhost launch mode.".into(),
            ));
        }
    };
    let mode = snapshot.mode.as_deref().unwrap_or("run");
    if !matches!(mode, "run" | "debug") {
        return Err(Error::Failed(format!("Unknown launch mode: {mode}")));
    }
    let chinese = crate::services::is_chinese_locale;
    let encoding = params["outputEncoding"].as_str();
    if !matches!(encoding, "default" | "gbk" | "utf-8") {
        return Err(Error::Failed(if chinese() {
            "请在 IIS Express 启动配置中选择默认、GBK 或 UTF-8 输出编码。".into()
        } else {
            "Choose Default, GBK, or UTF-8 output encoding in the IIS Express launch configuration.".into()
        }));
    }
    crate::services::ensure_debugger_version(plugin, project.as_ref())?;
    if encoding != "default" && plugin.debugger_version < Some(crate::services::NETFXDBG_OUTPUT_ENCODING_VERSION) {
        return Err(Error::Failed(if chinese() {
            "IIS Express 输出编码需要 netfxdbg 0.4.2 或更高版本。请更新 netfxdbg，或将此配置的输出编码设为默认。".into()
        } else {
            "IIS Express output encoding requires netfxdbg 0.4.2 or later. Update netfxdbg or set this configuration's output encoding to Default.".into()
        }));
    }
    let lan_config = lan.map(|(address, port)| lan_launch::prepare(
        plugin, project.as_ref(), snapshot.id.as_deref().unwrap_or_default(), resolved, &params["webDir"], address, port,
    )).transpose().inspect_err(lan_launch::report_config_failure)?;
    if params["buildMode"] != "none" {
        build(
            plugin,
            project.as_ref(),
            &params["projectPath"],
            &params["buildMode"],
            &params["configuration"],
            &params["msbuildPath"],
            web,
            Some(&task),
        )?;
    }
    if lan_config.is_some() {
        // Optional: a launch still works if the user hasn't granted diagnostic output.
        let _ = host::subscribe(openidea_plugin::EventKind::RunOutput);
    }
    let mut args = launch_args(&params, resolved, lan_config);
    let cwd = (!params["webDir"].is_empty()).then(|| params["webDir"].clone());
    let url = launch_url(base, &params["startPath"]);
    let lan_url = lan.and_then(|(address, port)| {
        let start = &params["startPath"];
        launch_url(Some(format!("http://{address}:{port}")), if crate::services::http_url(start) { "/" } else { start })
    });
    let open_browser = params["openBrowser"] == "true";
    let supports_browser = plugin.debugger_version >= Some(crate::services::NETFXDBG_BROWSER_VERSION);
    if open_browser && let Some(url) = &url {
        if supports_browser {
            args.extend(["--browser-url".into(), url.clone()]);
        } else if mode == "debug" {
            let (title, body) = if crate::services::is_chinese_locale() {
                ("请升级 netfxdbg", format!("调试时自动打开浏览器需要 netfxdbg 0.4.1 或更高版本。本次可手动访问 {url}。"))
            } else {
                ("Update netfxdbg", format!("Opening the browser on debug requires netfxdbg 0.4.1 or later. Open {url} manually for this session."))
            };
            host::notify(NotificationLevel::Warning, title, &body);
        }
    }
    params.insert("resolvedBitness".into(), resolved.into());
    params.insert("launchUrl".into(), url.clone().unwrap_or_default());
    params.insert("lanUrl".into(), lan_url.clone().unwrap_or_default());
    if let Some(id) = snapshot.id.filter(|id| !id.is_empty()) {
        plugin.prepared.insert(
            id,
            crate::LaunchInfo {
                root: scan.project_root,
                name: snapshot.name.unwrap_or_else(|| params["siteName"].clone()),
                args: args.clone(),
                url,
                open_browser_on_run_started: open_browser && !supports_browser,
                lan_startup: lan_url.as_ref().map(|_| lan_launch::StartupOutput::default()),
                lan_url,
            },
        );
    }
    Ok(Some(json!({"command": "netfxdbg", "args": args, "cwd": cwd, "debugAdapter": "netfxdbg", "params": params}).to_string()))
}

pub(crate) fn attach_args(pid: u64) -> Vec<String> {
    vec!["attach".into(), "--pid".into(), pid.to_string()]
}

pub fn build_args(path: &str, mode: &str, config: &str, msbuild: &str) -> Vec<String> {
    let mut args: Vec<_> = [
        "build",
        "--project",
        path,
        "--mode",
        mode,
        "--config",
        config,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    if !msbuild.is_empty() {
        args.extend(["--msbuild".into(), msbuild.into()]);
    }
    args
}

pub(crate) fn stream_build_process<W, K>(
    task: &Task,
    label: &str,
    mut wait_chunk: W,
    mut kill_child: K,
) -> Result<Option<i32>, Error>
where
    W: FnMut(u32) -> Result<host::Chunk, Error>,
    K: FnMut() -> Result<(), Error>,
{
    let mut status_line: String = label.chars().take(120).collect();
    let mut step = 0u32;
    loop {
        if task.is_cancelled() {
            let _ = kill_child();
            let _ = host::output_append(CHANNEL, "Build cancelled.\n");
            return Err(Error::Cancelled);
        }
        task.report(step, None, Some(&status_line));
        let chunk = match wait_chunk(250) {
            Ok(chunk) => chunk,
            Err(error) => {
                let _ = kill_child();
                return Err(error);
            }
        };
        if !chunk.stdout.is_empty() {
            let _ = host::output_append(CHANNEL, &chunk.stdout);
            if let Some(line) = chunk
                .stdout
                .lines()
                .rev()
                .map(str::trim)
                .find(|line| !line.is_empty())
            {
                status_line = line.chars().take(120).collect();
            }
        }
        if !chunk.stderr.is_empty() {
            let _ = host::output_append(CHANNEL, &chunk.stderr);
        }
        if let Some(code) = chunk.status {
            return Ok(Some(code));
        }
        step = step.saturating_add(1);
    }
}

pub fn build(
    plugin: &mut WebFormsPlugin,
    project: Option<&Project>,
    path: &str,
    mode: &str,
    config: &str,
    msbuild: &str,
    web: Option<&WebFormsProject>,
    task: Option<&Task>,
) -> Result<(), Error> {
    if ![".csproj", ".sln"].iter().any(|ext| path.to_ascii_lowercase().ends_with(ext)) {
        return Err(Error::Failed(
            "Enter a Web Forms project (.csproj) or solution (.sln) path before building.".into(),
        ));
    }
    if !matches!(mode, "safe" | "full" | "clean" | "rebuild") || !matches!(config, "Debug" | "Release") {
        return Err(Error::Failed(
            "Choose Safe, Full, Clean, or Rebuild and Debug or Release configuration.".into(),
        ));
    }
    crate::services::ensure_debugger_version(plugin, project)?;
    if matches!(mode, "full" | "rebuild")
        && host::setting_bool("warnOnBeforeBuildTransform").unwrap_or(true)
        && let Some(warning) = web.and_then(|web| web.before_build_warning.as_deref())
    {
        host::notify(NotificationLevel::Warning, "WebForms build", warning);
    }
    let name = web.map_or_else(|| crate::scanner::basename(path), |web| &web.name);
    let owned = task
        .is_none()
        .then(|| host::begin_task(&format!("Building {name}…"), true));
    let active_task = task.or(owned.as_ref()).unwrap();
    if active_task.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let command = Command::new("netfxdbg").args(build_args(path, mode, config, msbuild));
    let label = format!("Building {path} ({mode}, {config})");
    let _ = host::output_append(CHANNEL, &format!("\n{label}\n"));
    let child = match host::start_stream(&command, project, None) {
        Ok(child) => child,
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(error) => {
            let _ = host::output_append(CHANNEL, &format!("{error}\n"));
            let _ = host::output_reveal(CHANNEL);
            return Err(Error::Failed(format!(
                "Could not start netfxdbg build. See WebForms output: {error}"
            )));
        }
    };
    let _ = child.close_stdin();
    let (mut stdout, mut stderr) = (String::new(), String::new());
    let result = stream_build_process(active_task, &label, |ms| {
        #[cfg(test)]
        let chunk = match plugin.build_wait {
            Some(wait) => wait(&command, project, ms),
            None => child.wait(ms),
        }?;
        #[cfg(not(test))]
        let chunk = child.wait(ms)?;
        append_build_capture(&mut stdout, &chunk.stdout);
        append_build_capture(&mut stderr, &chunk.stderr);
        Ok(chunk)
    }, || child.kill());
    if result.is_ok() && let Some(root) = project.and_then(|project| project.root().ok()) {
        stdout.push('\n');
        stdout.push_str(&stderr);
        crate::diagnostics::publish_build_diagnostics(plugin, &root, directory(path), &stdout);
    }
    let status = match result {
            Err(error) if !matches!(error, Error::Cancelled) => {
                let _ = host::output_append(CHANNEL, &format!("{error}\n"));
                let _ = host::output_reveal(CHANNEL);
                return Err(error);
            }
            result => result?,
        };
    finish_build(status, host::output_reveal)
}

fn append_build_capture(output: &mut String, chunk: &str) {
    const LIMIT: usize = 1024 * 1024;
    let mut end = chunk.len().min(LIMIT.saturating_sub(output.len()));
    while !chunk.is_char_boundary(end) {
        end -= 1;
    }
    output.push_str(&chunk[..end]);
}

pub(crate) fn finish_build(
    status: Option<i32>,
    reveal_output: impl FnOnce(&str) -> Result<(), Error>,
) -> Result<(), Error> {
    if status != Some(0) {
        let _ = reveal_output(CHANNEL);
        return Err(Error::Failed(format!(
            "WebForms build failed ({}). See the WebForms output channel.",
            status.map_or_else(
                || "process terminated".into(),
                |status| format!("exit {status}")
            )
        )));
    }
    Ok(())
}

pub fn build_project(
    plugin: &mut WebFormsPlugin,
    project: &Project,
    scan: &WorkspaceScan,
    path: &str,
    mode: &str,
) -> Result<(), Error> {
    build_project_with_task(plugin, project, scan, path, mode, None)
}

pub(crate) fn build_project_with_task(
    plugin: &mut WebFormsPlugin,
    project: &Project,
    scan: &WorkspaceScan,
    path: &str,
    mode: &str,
    task: Option<&Task>,
) -> Result<(), Error> {
    let path = join_path(&scan.project_root, path);
    let web = scan
        .projects
        .iter()
        .find(|web| normalize_windows_path(&web.project_path) == normalize_windows_path(&path));
    let params = Defaults::read().params(web);
    build(
        plugin,
        Some(project),
        &path,
        mode,
        &path_value(&params, "configuration"),
        &path_value(&params, "msbuildPath"),
        web,
        task,
    )
}
