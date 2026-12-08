pub mod diagnostics;
pub mod project_view;
pub mod run_config;
pub mod scaffold;
pub mod scanner;
pub mod services;
pub mod webforms_lang;
pub mod webforms_providers;

use openidea_plugin::host::{self, Project, Task};
use openidea_plugin::project_view::{NativeNode, ProjectViewProvider, ProjectionNode};
use openidea_plugin::syntax::{Fold, Symbol, SyntaxProvider, Token};
use openidea_plugin::{
    Context, Debugger, Error, Event, EventKind, ExecutionConfigurations, FileDialog, FileFilter,
    Invocation, NotificationLevel, OutputMode, PickItem, Plugin, PluginExecutionConfiguration,
    PluginLaunchConfiguration, PluginRunConfiguration, RunAnything, RunAnythingItem,
};
use scanner::{WorkspaceScan, directory, normalize_windows_path};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
struct LaunchInfo {
    root: String,
    name: String,
    args: Vec<String>,
    url: Option<String>,
    open_browser: bool,
}

#[derive(Default)]
pub struct WebFormsPlugin {
    scans: BTreeMap<String, WorkspaceScan>,
    environments: BTreeMap<String, Value>,
    prepared: BTreeMap<String, LaunchInfo>,
    running: BTreeMap<String, LaunchInfo>,
    selections: BTreeMap<String, String>,
    published_diagnostics: BTreeMap<String, BTreeSet<String>>,
    debugger_version: Option<services::DebuggerVersion>,
    editor_roots: BTreeMap<String, Vec<String>>,
    #[cfg(test)]
    build_wait: Option<fn(&host::Command, Option<&Project>, u32) -> Result<host::Chunk, Error>>,
    #[cfg(test)]
    scaffold_write: Option<Box<dyn FnMut(&Project, &str, &str) -> Result<(), Error>>>,
}

impl WebFormsPlugin {
    fn cache_editor_roots(&mut self, project: &Project) {
        if let Ok(root) = project.root() {
            let roots = project.find_files("**/*.csproj", 1_024).unwrap_or_default()
                .into_iter().map(|path| directory(&path).to_owned()).collect();
            self.editor_roots.insert(root, roots);
        }
    }

    fn scan(&mut self, project: &Project, force: bool) -> Result<WorkspaceScan, Error> {
        self.scan_with_task(project, force, None)
    }

    fn scan_with_task(
        &mut self,
        project: &Project,
        force: bool,
        task: Option<&Task>,
    ) -> Result<WorkspaceScan, Error> {
        let root = project.root()?;
        if force || !self.scans.contains_key(&root) {
            self.scans.insert(
                root.clone(),
                scanner::scan_workspace_with_task(project, task)?,
            );
            self.update_status();
        }
        Ok(self.scans[&root].clone())
    }

    fn update_status(&self) {
        services::update_status_bar(
            self.scans.values().map(|scan| scan.projects.len()).sum(),
            self.running.len(),
        );
    }

    fn refresh_services(&self) {
        host::refresh_view(services::SERVICES);
        self.update_status();
    }

    fn rescan_services(&mut self, project: Option<&Project>) -> Result<(), Error> {
        let task = host::begin_task("Refreshing WebForms services…", true);
        if let Some(project) = project {
            let scan = self.scan_with_task(project, true, Some(&task))?;
            services::post_scan(&scan).ok();
        }
        self.refresh_services();
        Ok(())
    }

    fn selection(&self, project: Option<&Project>) -> Option<&str> {
        self.selections
            .get(&project?.root().ok()?)
            .map(String::as_str)
    }

    fn selected_url(
        &mut self,
        key: &str,
        project: Option<&Project>,
    ) -> Result<Option<String>, Error> {
        if let Some(id) = key.strip_prefix("running:") {
            return Ok(self.running.get(id).and_then(|run| run.url.clone()));
        }
        let Some(project) = project else {
            return Ok(None);
        };
        let scan = self.scan(project, false)?;
        Ok(scan
            .sites
            .iter()
            .find(|site| services::site_key(site) == key)
            .and_then(|site| site.bindings.iter().find_map(|binding| binding.url.clone())))
    }

    fn build_selection(
        &mut self,
        project: &Project,
        ctx: Option<&Invocation>,
        arg: Option<&str>,
        mode: &str,
    ) -> Result<(), Error> {
        let task = host::begin_task("Preparing WebForms build…", true);
        let scan = self.scan_with_task(project, false, Some(&task))?;
        let supplied = command_argument(arg, &["projectPath", "path", "key"]);
        let selected = ctx.and_then(|ctx| ctx.selected_paths().into_iter().next());
        let editor = ctx.and_then(Invocation::editor).map(|editor| editor.path());
        let target = supplied
            .as_deref()
            .or(selected.as_deref())
            .or_else(|| self.selection(Some(project)))
            .or(editor.as_deref())
            .unwrap_or_default()
            .trim_start_matches("project:");
        let target_key = normalize_windows_path(target);
        let matching: Vec<_> = scan
            .projects
            .iter()
            .filter(|web| {
                let key = normalize_windows_path(&web.project_path);
                let directory = normalize_windows_path(&web.web_dir);
                key == target_key
                    || target_key.starts_with(&format!("{directory}/"))
                    || scan.solutions.iter().any(|solution| {
                        normalize_windows_path(&solution.path) == target_key
                            && solution
                                .project_paths
                                .iter()
                                .any(|path| normalize_windows_path(path) == key)
                    })
            })
            .collect();
        let available: Vec<_> = if matching.is_empty() {
            scan.projects.iter().collect()
        } else {
            matching
        };
        let path = match available.as_slice() {
            [] => {
                return Err(Error::Failed(
                    "Open a WebForms workspace and scan for projects before building.".into(),
                ));
            }
            [web] => web.project_path.clone(),
            _ => {
                let items: Vec<_> = available
                    .iter()
                    .map(|web| {
                        PickItem::new(&web.project_path, &web.name).description(&web.project_path)
                    })
                    .collect();
                host::pick("Select a WebForms project to build", &items)?.ok_or(Error::Cancelled)?
            }
        };
        run_config::build_project_with_task(self, project, &scan, &path, mode, Some(&task))
    }

    fn open_solution(&mut self, project: Option<&Project>, explicit: Option<String>) -> Result<(), Error> {
        const TITLE: &str = "Open Visual Studio Solution (.sln)";
        const BROWSE: &str = "__browse__";
        let path = if let Some(path) = explicit {
            path
        } else {
            let scan = project.map(|project| self.scan(project, false)).transpose()?.unwrap_or_default();
            let choice = if scan.solutions.is_empty() {
                BROWSE.into()
            } else {
                let mut items = solution_items(&scan);
                items.push(PickItem::new(BROWSE, "Browse for .sln file…")
                    .description("Choose any Visual Studio solution on disk"));
                host::pick(TITLE, &items)?.ok_or(Error::Cancelled)?
            };
            if choice == BROWSE {
                host::pick_file(TITLE, &FileDialog {
                    save: false,
                    name: None,
                    filters: vec![FileFilter {
                        name: "Visual Studio Solutions".into(),
                        extensions: vec!["sln".into()],
                    }],
                })?.ok_or(Error::Cancelled)?
            } else {
                choice
            }
        };
        if !is_solution(&path) {
            return Err(Error::Failed("Choose a Visual Studio solution (.sln) file.".into()));
        }
        host::open_project(directory(&path), true)
    }

    fn build_solution(&mut self, project: &Project, explicit: Option<String>) -> Result<(), Error> {
        let task = host::begin_task("Preparing solution build…", true);
        let scan = self.scan_with_task(project, false, Some(&task))?;
        let path = if let Some(path) = explicit {
            path
        } else {
            let items = solution_items(&scan);
            if items.is_empty() {
                return Err(Error::NotFound("No Visual Studio solutions in this workspace.".into()));
            }
            host::pick("Select a solution to build", &items)?.ok_or(Error::Cancelled)?
        };
        run_config::build_project_with_task(self, project, &scan, &path, "full", Some(&task))
    }
}

fn is_solution(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".sln")
}

fn explicit_solution(ctx: &Invocation, arg: Option<&str>) -> Option<String> {
    command_argument(arg, &["path", "solutionPath"])
        .filter(|path| is_solution(path))
        .or_else(|| ctx.selected_paths().into_iter().find(|path| is_solution(path)))
}

fn solution_items(scan: &WorkspaceScan) -> Vec<PickItem> {
    scan.solutions.iter().map(|solution| {
        PickItem::new(&solution.path, &solution.name).description(&solution.path)
    }).collect()
}

fn command_argument(arg: Option<&str>, keys: &[&str]) -> Option<String> {
    let arg = arg?.trim();
    if arg.is_empty() {
        return None;
    }
    match serde_json::from_str::<Value>(arg) {
        Ok(Value::String(value)) => Some(value),
        Ok(Value::Object(object)) => keys
            .iter()
            .find_map(|key| object.get(*key)?.as_str().map(str::to_owned)),
        _ => Some(arg.into()),
    }
}

impl Plugin for WebFormsPlugin {
    fn activate(&mut self, _ctx: &Context) -> Result<(), Error> {
        host::set_console_links(&services::console_link_rules())?;
        host::set_console_rules(&services::console_highlight_rules())?;
        for kind in [
            EventKind::FilesChanged,
            EventKind::RunStarted,
            EventKind::RunExited,
            EventKind::ProjectClosed,
            EventKind::SettingsChanged,
        ] {
            host::subscribe(kind)?;
        }
        for project in host::projects()? {
            self.cache_editor_roots(&project);
        }
        self.update_status();
        Ok(())
    }

    fn deactivate(&mut self) {
        host::remove_status_item("webforms-status");
    }

    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        if id == "prepare-run-config" {
            return run_config::prepare_run_config(self, ctx, arg);
        }
        let project = ctx.project();
        let workspace = || {
            project
                .as_ref()
                .ok_or_else(|| Error::Failed("Open a WebForms workspace first.".into()))
        };
        match id {
            "scan-and-add-configs" => {
                let scan = run_config::scan_and_upsert(self, workspace()?)?;
                services::post_scan(&scan).ok();
            }
            "build-safe" | "build-full" | "build-clean" | "build-rebuild" => self.build_selection(
                workspace()?,
                Some(ctx),
                arg,
                id.trim_start_matches("build-"),
            )?,
            "build-solution" => self.build_solution(workspace()?, explicit_solution(ctx, arg))?,
            "new-webforms-item" => scaffold::run_new_webforms_item(self, ctx, arg)?,
            "open-plugin-permissions" => host::open_permissions()?,
            "switch-code-behind" => {
                let path = command_argument(arg, &["path"])
                    .or_else(|| ctx.editor().map(|editor| editor.path()))
                    .ok_or_else(|| {
                        Error::Failed(
                            "Open a WebForms markup, code-behind, or designer file.".into(),
                        )
                    })?;
                let project = workspace()?;
                let target = webforms_lang::next_code_behind_target(&path, |candidate| {
                    project.exists(candidate).unwrap_or(false)
                })
                .ok_or_else(|| Error::Failed("No matching WebForms file was found.".into()))?;
                host::open_editor(&target, None)?;
            }
            "attach-process" => {
                services::attach(self, project.as_ref(), arg.and_then(|arg| arg.parse().ok()))?
            }
            "health-check" => services::health_command(self, project.as_ref())?,
            "open-panel" => host::reveal_view(services::PANEL)?,
            "debugger-upgrade-guide" => host::open_url(services::RELEASES_URL)?,
            "open-console-url" => {
                let key = command_argument(arg, &["key"])
                    .filter(|key| key.starts_with("site:") || key.starts_with("running:"))
                    .or_else(|| {
                        if arg.is_none() {
                            self.selection(project.as_ref()).map(str::to_owned)
                        } else {
                            None
                        }
                    });
                if let Some(key) = key {
                    let url = self.selected_url(&key, project.as_ref())?.ok_or_else(|| {
                        Error::Failed("The selected site has no HTTP binding.".into())
                    })?;
                    services::open_console_url(&url)?;
                } else {
                    services::open_console_url(arg.unwrap_or_default())?;
                }
            }
            "open-solution-workspace" => {
                self.open_solution(project.as_ref(), explicit_solution(ctx, arg))?;
            }
            "refresh-services" => self.rescan_services(project.as_ref())?,
            "stop-site" => {
                let key = command_argument(arg, &["key", "id"]);
                let id = key
                    .as_deref()
                    .or_else(|| self.selection(project.as_ref()))
                    .and_then(|key| key.strip_prefix("running:"))
                    .ok_or_else(|| {
                        Error::Failed("Select a running IIS Express site in Services.".into())
                    })?;
                let root = workspace()?.root()?;
                if !self.running.get(id).is_some_and(|run| run.root == root) {
                    return Err(Error::NotFound(format!(
                        "Running IIS Express session {id} was not found."
                    )));
                }
                host::stop_run(id)?;
            }
            _ => return Err(Error::NotFound(id.into())),
        }
        Ok(None)
    }

    fn handle_events(&mut self, events: &[Event], ctx: &Invocation) {
        let mut refresh = false;
        for event in events {
            match event {
                Event::Other { kind, .. } if kind == "run-started" => {
                    if let Some(start) = event.run_started()
                        && let Some(run) = self.prepared.get(&start.config).cloned()
                    {
                        if run.open_browser
                            && let Some(url) = &run.url
                            && let Err(error) = host::open_url(url)
                        {
                            services::report_browser_error(&error);
                        }
                        self.running.insert(start.id, run);
                        refresh = true;
                    }
                }
                Event::Other { kind, .. } if kind == "run-exited" => {
                    if let Some(exit) = event.run_exited() {
                        refresh |= self.running.remove(&exit.id).is_some();
                    }
                }
                Event::FilesChanged(change) => {
                    let changed = change
                        .created
                        .iter()
                        .chain(&change.modified)
                        .chain(&change.removed)
                        .any(|path| {
                            let path = path.to_ascii_lowercase();
                            path.ends_with(".sln")
                                || path.ends_with(".csproj")
                                || path.ends_with("web.config")
                                || path.ends_with("applicationhost.config")
                        });
                    if changed {
                        let root = change
                            .project
                            .clone()
                            .or_else(|| ctx.project()?.root().ok());
                        if let Some(root) = root {
                            self.scans.remove(&root);
                            if let Some(project) = ctx.project().filter(|project| {
                                project.root().ok().as_deref() == Some(root.as_str())
                            }) && let Ok(scan) = self.scan(&project, false)
                            {
                                self.cache_editor_roots(&project);
                                services::post_scan(&scan).ok();
                            }
                            refresh = true;
                        }
                    }
                }
                Event::ProjectClosed(root) => {
                    self.scans.remove(root);
                    self.environments.remove(root);
                    self.editor_roots.remove(root);
                    self.selections.remove(root);
                    self.prepared.retain(|_, run| run.root != *root);
                    self.running.retain(|_, run| run.root != *root);
                    refresh = true;
                }
                Event::Other { kind, .. } if kind == "settings-changed" => {
                    self.environments.clear();
                    host::refresh_project_view("webforms-nested", None).ok();
                    refresh = true;
                }
                _ => {}
            }
        }
        if refresh {
            self.refresh_services();
        }
    }
}

impl SyntaxProvider for WebFormsPlugin {
    fn highlights(&mut self, language: &str, text: &str) -> Vec<Token> {
        if language == "webforms" {
            webforms_lang::highlight_webforms(text)
        } else {
            Vec::new()
        }
    }

    fn outline(&mut self, language: &str, text: &str) -> Vec<Symbol> {
        if language == "webforms" {
            webforms_lang::outline_webforms(text)
        } else {
            Vec::new()
        }
    }

    fn folding(&mut self, language: &str, text: &str) -> Vec<Fold> {
        if language == "webforms" {
            webforms_lang::folding_webforms(text)
        } else {
            Vec::new()
        }
    }
}

impl ProjectViewProvider for WebFormsPlugin {
    fn modify_children(
        &mut self,
        view_id: &str,
        parent: &NativeNode,
        children: &[NativeNode],
        _settings: &str,
        _ctx: &Invocation<'_>,
    ) -> Option<Vec<ProjectionNode>> {
        if view_id != "webforms-nested" {
            return None;
        }
        project_view::group_webforms_children(
            parent,
            children,
            host::setting_bool("enableProjectViewNesting").unwrap_or(true),
        )
    }
}

const QUICK_ACTIONS: &[&str] = &[
    "scan",
    "build-safe",
    "build-full",
    "clean",
    "rebuild",
    "build-solution",
    "health",
    "panel",
    "refresh",
];

impl RunAnything for WebFormsPlugin {
    fn suggest(&mut self, _project: &str, prefix: &str, text: &str) -> Vec<RunAnythingItem> {
        if prefix != "webforms" {
            return Vec::new();
        }
        QUICK_ACTIONS
            .iter()
            .filter_map(|action| {
                let label = format!("{prefix} {action}");
                label
                    .starts_with(text.trim_start())
                    .then_some(RunAnythingItem {
                        label,
                        ..Default::default()
                    })
            })
            .collect()
    }

    fn run(&mut self, project: &str, prefix: &str, line: &str) -> bool {
        if prefix != "webforms" {
            return false;
        }
        let mut words = line.split_whitespace();
        if words.next() != Some(prefix) {
            return false;
        }
        let action = words.next().unwrap_or("panel");
        if words.next().is_some() {
            return false;
        }
        let project = host::invoking_project().or_else(|| host::project_of(project));
        let workspace = || {
            project
                .as_ref()
                .ok_or_else(|| Error::Failed("Open a WebForms workspace first.".into()))
        };
        let result = match action {
            "panel" => host::reveal_view(services::PANEL),
            "health" => services::health_command(self, project.as_ref()),
            "scan" => workspace()
                .and_then(|project| run_config::scan_and_upsert(self, project))
                .map(|scan| {
                    services::post_scan(&scan).ok();
                }),
            "refresh" => workspace().and_then(|project| self.rescan_services(Some(project))),
            "build-safe" | "build-full" | "clean" | "rebuild" => workspace().and_then(|project| {
                self.build_selection(project, None, None, action.trim_start_matches("build-"))
            }),
            "build-solution" => workspace().and_then(|project| self.build_solution(project, None)),
            _ => return false,
        };
        if let Err(error) = result {
            host::notify(NotificationLevel::Error, "WebForms", &error.to_string());
        }
        true
    }
}

impl ExecutionConfigurations for WebFormsPlugin {
    fn execution_configurations(&mut self, root: &str) -> Vec<PluginExecutionConfiguration> {
        if !self.editor_roots.contains_key(root) && let Some(project) = host::project_of(root) {
            self.cache_editor_roots(&project);
        }
        let cached = self.scans.get(root).is_some_and(|scan| {
            !scan.projects.is_empty() || !scan.solutions.is_empty()
        });
        let detected = cached || host::project_of(root).is_some_and(|project| {
            [
                "**/*.csproj",
                "**/*.sln",
                "**/Web.config",
                "**/web.config",
            ]
            .iter()
            .any(|pattern| {
                project
                    .find_files(pattern, 1)
                    .is_ok_and(|files| !files.is_empty())
            })
        });
        if !detected {
            return Vec::new();
        }
        vec![PluginExecutionConfiguration {
            launch: PluginLaunchConfiguration {
                config: PluginRunConfiguration {
                    id: "netfx-attach".into(),
                    name: "Attach to .NET Framework Process".into(),
                    program: "netfxdbg".into(),
                    args: vec!["attach".into()],
                    ..Default::default()
                },
                env: vec![],
                debugger: Some(Debugger::Launch { language: "webforms".into() }),
            },
            output_mode: OutputMode::Pipes,
        }]
    }
}

openidea_plugin::register_plugin!(
    WebFormsPlugin,
    syntax,
    views,
    details,
    project_view,
    run_anything,
    execution_configurations,
    providers,
    diagnostics
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
