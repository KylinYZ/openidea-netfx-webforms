pub mod diagnostics;
mod lan_launch;
pub mod project_view;
pub mod run_config;
pub mod scaffold;
pub mod scanner;
pub mod services;
mod solution_view;
pub mod webforms_lang;
pub mod webforms_providers;

use openidea_plugin::host::{self, Project, Task};
use openidea_plugin::project_view::{NativeNode, ProjectViewProvider, ProjectionNode};
use openidea_plugin::syntax::{Fold, Symbol, SyntaxProvider, Token};
use openidea_plugin::{
    Context, Debugger, Error, Event, EventKind, ExecutionConfigurations, FileDialog, FileFilter, FileKind,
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
    open_browser_on_run_started: bool,
    lan_url: Option<String>,
    lan_startup: Option<lan_launch::StartupOutput>,
}

#[derive(Default)]
pub struct WebFormsPlugin {
    scans: BTreeMap<String, WorkspaceScan>,
    environments: BTreeMap<String, Value>,
    prepared: BTreeMap<String, LaunchInfo>,
    running: BTreeMap<String, LaunchInfo>,
    selections: BTreeMap<String, String>,
    solution_views: BTreeMap<String, solution_view::SolutionView>,
    published_diagnostics: BTreeMap<String, BTreeSet<String>>,
    debugger_version: Option<services::DebuggerVersion>,
    debugger_version_notice_shown: bool,
    editor_roots: BTreeMap<String, Vec<String>>,
    dotnet_detection: BTreeMap<String, bool>,
    #[cfg(test)]
    build_wait: Option<fn(&host::Command, Option<&Project>, u32) -> Result<host::Chunk, Error>>,
    #[cfg(test)]
    scaffold_write: Option<Box<dyn FnMut(&Project, &str, &str) -> Result<(), Error>>>,
}

impl WebFormsPlugin {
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
            self.dotnet_detection.remove(&dotnet_root_identity(&root));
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

    fn solution_view(&mut self, root: &str) -> &mut solution_view::SolutionView {
        self.solution_views
            .entry(dotnet_root_identity(root))
            .or_insert_with(|| solution_view::SolutionView::restore(root))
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

    fn open_solution(
        &mut self,
        project: Option<&Project>,
        explicit: Option<String>,
    ) -> Result<(), Error> {
        const TITLE: &str = "Open Visual Studio Solution (.sln)";
        const BROWSE: &str = "__browse__";
        let path = if let Some(path) = explicit {
            path
        } else {
            let scan = project
                .map(|project| self.scan(project, false))
                .transpose()?
                .unwrap_or_default();
            let choice = if scan.solutions.is_empty() {
                BROWSE.into()
            } else {
                let mut items = solution_items(&scan);
                items.push(
                    PickItem::new(BROWSE, "Browse for .sln file…")
                        .description("Choose any Visual Studio solution on disk"),
                );
                host::pick(TITLE, &items)?.ok_or(Error::Cancelled)?
            };
            if choice == BROWSE {
                host::pick_file(
                    TITLE,
                    &FileDialog {
                        save: false,
                        name: None,
                        filters: vec![FileFilter {
                            name: "Visual Studio Solutions".into(),
                            extensions: vec!["sln".into()],
                        }],
                    },
                )?
                .ok_or(Error::Cancelled)?
            } else {
                choice
            }
        };
        if !is_solution(&path) {
            return Err(Error::Failed(
                "Choose a Visual Studio solution (.sln) file.".into(),
            ));
        }
        self.open_solution_entry(project, &scanner::normalize(&path))
    }

    fn build_solution(&mut self, project: &Project, explicit: Option<String>) -> Result<(), Error> {
        let task = host::begin_task("Preparing solution build…", true);
        let scan = self.scan_with_task(project, false, Some(&task))?;
        let path = if let Some(path) = explicit {
            path
        } else {
            let items = solution_items(&scan);
            if items.is_empty() {
                return Err(Error::NotFound(
                    "No Visual Studio solutions in this workspace.".into(),
                ));
            }
            host::pick("Select a solution to build", &items)?.ok_or(Error::Cancelled)?
        };
        run_config::build_project_with_task(self, project, &scan, &path, "full", Some(&task))
    }

    fn open_dotnet_workspace(
        &self,
        project: Option<&Project>,
        explicit: Option<String>,
    ) -> Result<(), Error> {
        let path = match explicit {
            Some(path) => project
                .map(Project::root)
                .transpose()
                .map(|root| {
                    scanner::normalize(&scanner::join_path(root.as_deref().unwrap_or_default(), &path))
                }),
            None => Self::pick_dotnet_entry(project),
        };
        let result = path.and_then(|path| self.open_solution_entry(project, &path));
        if let Err(error) = &result
            && !matches!(error, Error::Cancelled)
        {
            let title = if services::is_chinese_locale() {
                "无法打开 .NET 项目"
            } else {
                "Could not open .NET project"
            };
            host::confirm(title, &error.to_string())?;
        }
        result
    }

    fn pick_dotnet_entry(project: Option<&Project>) -> Result<String, Error> {
        const BROWSE: &str = "__browse__";
        let chinese = services::is_chinese_locale();
        let title = if chinese {
            "打开 .NET 解决方案或项目"
        } else {
            "Open .NET Solution or Project"
        };
        let entries = project
            .map(solution_view::discover_entries)
            .transpose()?
            .unwrap_or_default();
        let choice = if entries.is_empty() {
            BROWSE.into()
        } else {
            let mut items: Vec<_> = entries
                .iter()
                .map(|path| PickItem::new(path, scanner::basename(path)).description(path))
                .collect();
            items.push(PickItem::new(
                BROWSE,
                if chinese {
                    "从磁盘选择…"
                } else {
                    "Browse on disk…"
                },
            ));
            host::pick(title, &items)?.ok_or(Error::Cancelled)?
        };
        if choice != BROWSE {
            return Ok(choice);
        }
        let path = host::pick_file(
            title,
            &FileDialog {
                save: false,
                name: None,
                filters: vec![FileFilter {
                    name: title.into(),
                    extensions: ["sln", "slnx", "csproj"]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                }],
            },
        )?
        .ok_or(Error::Cancelled)?;
        Ok(scanner::normalize(&path))
    }

    fn open_solution_entry(&self, project: Option<&Project>, path: &str) -> Result<(), Error> {
        let absolute = path.starts_with('/') || path.as_bytes().get(1..3) == Some(b":/");
        if !absolute || !solution_view::is_entry(path) || directory(path).is_empty() {
            return Err(Error::Invalid(if services::is_chinese_locale() {
                "请选择一个 .sln、.slnx 或 .csproj 文件。"
            } else {
                "Choose a .sln, .slnx or .csproj file."
            }.into()));
        }

        if let Some(project) = project {
            let root = project.root()?;
            let root_key = dotnet_root_identity(&root);
            let path_key = dotnet_root_identity(path);
            if path_key.starts_with(&format!("{}/", root_key.trim_end_matches('/'))) {
                if project.stat(path)?.kind != FileKind::File {
                    return Err(Error::Invalid(format!("'{path}' is not a file.")));
                }
                host::storage::set(&dotnet_entry_key(&root), path)?;
                host::refresh_view(solution_view::ID);
                return host::reveal_view(solution_view::ID);
            }
        }

        // The host opens directories. Save the entry before handing off so the
        // destination view can restore it on its first render.
        let target_root = directory(path);
        let key = dotnet_entry_key(target_root);
        let previous = host::storage::get(&key)?;
        host::storage::set(&key, path)?;
        if let Err(error) = host::open_project(target_root, true) {
            match previous {
                Some(previous) => host::storage::set(&key, &previous)?,
                None => host::storage::delete(&key)?,
            }
            return Err(error);
        }
        host::refresh_view(solution_view::ID);
        Ok(())
    }
}

fn dotnet_root_identity(path: &str) -> String {
    let path = scanner::normalize(path);
    if path.as_bytes().get(1..3) == Some(b":/") || path.starts_with("//") {
        path.to_lowercase()
    } else {
        path
    }
}

fn dotnet_entry_key(root: &str) -> String {
    format!("dotnet-entry:{}", dotnet_root_identity(root))
}

fn is_solution(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".sln")
}

fn explicit_solution(ctx: &Invocation, arg: Option<&str>) -> Option<String> {
    command_argument(arg, &["path", "solutionPath"])
        .filter(|path| is_solution(path))
        .or_else(|| {
            ctx.selected_paths()
                .into_iter()
                .find(|path| is_solution(path))
        })
}

fn solution_items(scan: &WorkspaceScan) -> Vec<PickItem> {
    scan.solutions
        .iter()
        .map(|solution| PickItem::new(&solution.path, &solution.name).description(&solution.path))
        .collect()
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
            "scan-and-add-configs" => services::scan_workspace(self, workspace()?)?,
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
            "show-solution-explorer" => host::reveal_view(solution_view::ID)?,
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
            "open-dotnet-workspace" => {
                let path = command_argument(arg, &["path", "solutionPath", "projectPath"]).or_else(|| {
                    ctx.selected_paths()
                        .into_iter()
                        .find(|path| solution_view::is_entry(path))
                });
                self.open_dotnet_workspace(project.as_ref(), path)?;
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
        let mut refresh_solutions = false;
        let mut project_tree_expanded = false;
        let mut rescan_roots = BTreeSet::new();
        for event in events {
            match event {
                Event::Other { kind, .. } if kind == "project-tree-expanded" => {
                    project_tree_expanded = true;
                }
                Event::Other { kind, .. } if kind == "run-started" => {
                    if let Some(start) = event.run_started()
                        && let Some(run) = self.prepared.get(&start.config).cloned()
                    {
                        if run.open_browser_on_run_started
                            && !start.debug
                            && let Some(url) = &run.url
                            && let Err(error) = host::open_url(url)
                        {
                            services::report_browser_error(&error);
                        }
                        self.running.insert(start.id, run);
                        refresh = true;
                    }
                }
                Event::Other { kind, data } if kind == "run-output" => {
                    if let Ok(output) = serde_json::from_str::<openidea_plugin::RunOutputEvent>(data)
                        && let Some(run) = self.running.get_mut(&output.run_id)
                        && let (Some(url), Some(startup)) = (&run.lan_url, run.lan_startup.as_mut())
                    {
                        startup.push(&output.text);
                        if !startup.reported && startup.registration_failed() {
                            startup.reported = true;
                            lan_launch::report_startup_failure(url, startup);
                        }
                    }
                }
                Event::Other { kind, .. } if kind == "run-exited" => {
                    if let Some(exit) = event.run_exited()
                        && let Some(run) = self.running.remove(&exit.id)
                    {
                        refresh = true;
                        if let (Some(url), Some(startup)) = (&run.lan_url, run.lan_startup)
                            && !exit.killed && !startup.reported && !startup.ready()
                            && (exit.status != Some(0) || startup.failed())
                        {
                            lan_launch::report_startup_failure(url, &startup);
                        }
                    }
                }
                Event::FilesChanged(change) => {
                    let mut solution_changed = false;
                    let mut config_changed = false;
                    for path in change
                        .created
                        .iter()
                        .chain(&change.modified)
                        .chain(&change.removed)
                    {
                        let path = path.to_ascii_lowercase();
                        solution_changed |= solution_view::is_entry(&path);
                        config_changed |= matches!(
                            scanner::basename(&path),
                            "web.config" | "applicationhost.config"
                        );
                    }
                    refresh_solutions |= solution_changed;
                    let root = change
                        .project
                        .clone()
                        .or_else(|| ctx.project()?.root().ok());
                    // A directory rename can add or remove nested project markers.
                    if (solution_changed
                        || config_changed
                        || !change.created.is_empty()
                        || !change.removed.is_empty())
                        && let Some(root) = &root
                    {
                        let key = dotnet_root_identity(root);
                        self.dotnet_detection.remove(&key);
                        if (!change.created.is_empty() || !change.removed.is_empty())
                            && let Some(view) = self.solution_views.get_mut(&key)
                        {
                            view.invalidate_entries();
                        }
                    }
                    if solution_changed || config_changed {
                        if let Some(root) = root {
                            self.editor_roots.remove(&root);
                            let was_scanned = self.scans.remove(&root).is_some();
                            if was_scanned {
                                rescan_roots.insert(root);
                            }
                            refresh |= was_scanned;
                        }
                    }
                }
                Event::ProjectClosed(root) => {
                    let key = dotnet_root_identity(root);
                    refresh_solutions |= self.solution_views.remove(&key).is_some();
                    self.scans.remove(root);
                    self.environments.remove(root);
                    self.editor_roots.remove(root);
                    self.dotnet_detection.remove(&key);
                    rescan_roots.remove(root);
                    self.published_diagnostics.remove(&normalize_windows_path(root));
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
        if project_tree_expanded
            && let Some(project) = ctx.project()
            && let Ok(root) = project.root()
            && let Err(error) = self
                .solution_view(&root)
                .reveal_for_workspace(&project, &root)
            && !matches!(error, Error::Cancelled | Error::Denied(_))
        {
            host::log(
                openidea_plugin::LogLevel::Warn,
                &format!("Could not open Solution Explorer automatically: {error}"),
            );
        }
        // One scan per affected workspace, after all changes and closes in the batch.
        if let Some(project) = ctx.project()
            && let Ok(root) = project.root()
            && rescan_roots.contains(&root)
            && let Ok(scan) = self.scan(&project, false)
        {
            services::post_scan(&scan).ok();
        }
        if refresh {
            self.refresh_services();
        }
        if refresh_solutions {
            host::refresh_view(solution_view::ID);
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
            "scan" => workspace().and_then(|project| services::scan_workspace(self, project)),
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
        let cached = self
            .scans
            .get(root)
            .is_some_and(|scan| !scan.projects.is_empty() || !scan.solutions.is_empty());
        let key = dotnet_root_identity(root);
        let detected = cached
            || match self.dotnet_detection.get(&key) {
                Some(detected) => *detected,
                None => {
                    let result = host::project_of(root)
                        .and_then(|project| detect_dotnet_workspace(&project).ok());
                    if let Some(detected) = result {
                        self.dotnet_detection.insert(key, detected);
                    }
                    result.unwrap_or(false)
                }
            };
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
                debugger: Some(Debugger::Launch {
                    language: "webforms".into(),
                }),
            },
            output_mode: OutputMode::Pipes,
        }]
    }
}

fn detect_dotnet_workspace(project: &Project) -> Result<bool, Error> {
    let mut failure = None;
    for pattern in [
        "**/*.csproj",
        "**/*.sln",
        "**/*.slnx",
        "**/Web.config",
        "**/web.config",
    ] {
        match project.find_files(pattern, 1) {
            Ok(files) if !files.is_empty() => return Ok(true),
            Err(error) => failure = Some(error),
            _ => {}
        }
    }
    failure.map_or(Ok(false), Err)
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod cold_start_tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    const ROOT: &str = "/Work";

    #[test]
    fn only_project_tree_events_can_activate_the_plugin_in_the_background() {
        let manifest = include_str!("../plugin.toml");
        let activators: Vec<_> = manifest
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("\"on-event:"))
            .collect();
        assert_eq!(activators, ["\"on-event:project-tree-expanded\","]);
        assert!(!manifest.contains("\"on-language:csharp\""));
        let mock = MockHost::install().with_capabilities(&["events"]);
        mock.on_own_command("open-console-url", |_| Ok(None));
        let mut plugin = WebFormsPlugin::default();
        plugin.activate(&Context::default()).unwrap();
        for kind in [
            EventKind::FilesChanged,
            EventKind::RunStarted,
            EventKind::RunExited,
            EventKind::ProjectClosed,
            EventKind::SettingsChanged,
        ] {
            assert!(mock.subscriptions().contains(&kind));
        }
        assert!(plugin.scans.is_empty());
        assert!(mock.process_runs().is_empty());
    }

    #[test]
    fn negative_detection_is_cached_until_a_file_is_created() {
        let mock = MockHost::install().with_capabilities(&["project.read"]);
        mock.set_project_root(Some(ROOT));
        mock.add_file("/Work/README.md", "");
        let mut plugin = WebFormsPlugin::default();
        assert!(plugin.execution_configurations(ROOT).is_empty());
        mock.add_file("/Work/Nested/Portal.csproj", "<Project/>");
        assert!(plugin.execution_configurations(ROOT).is_empty());
        plugin.handle_events(
            &[Event::FilesChanged(openidea_plugin::FilesChanged {
                project: Some(ROOT.into()),
                created: vec!["/Work/Nested".into()],
                ..Default::default()
            })],
            &mock.invocation(),
        );
        assert_eq!(plugin.execution_configurations(ROOT).len(), 1);
        assert!(plugin.scans.is_empty());
        assert!(mock.process_runs().is_empty());
    }

    #[test]
    fn failed_detection_is_retried_instead_of_cached() {
        let mock = MockHost::install().with_capabilities(&[]);
        mock.set_project_root(Some(ROOT));
        let mut plugin = WebFormsPlugin::default();
        assert!(plugin.execution_configurations(ROOT).is_empty());
        assert!(plugin.dotnet_detection.is_empty());
        let mock = mock.with_capabilities(&["project.read"]);
        mock.add_file("/Work/Portal.csproj", "<Project/>");
        assert_eq!(plugin.execution_configurations(ROOT).len(), 1);
    }

    #[test]
    fn slnx_workspace_is_detected_without_scanning_iis() {
        let mock = MockHost::install().with_capabilities(&["project.read"]);
        mock.set_project_root(Some(ROOT));
        mock.add_file("/Work/Nested/Portal.slnx", "<Solution/>");
        let mut plugin = WebFormsPlugin::default();
        assert_eq!(plugin.execution_configurations(ROOT).len(), 1);
        assert_eq!(plugin.execution_configurations(ROOT).len(), 1);
        assert!(plugin.scans.is_empty());
        assert!(mock.process_runs().is_empty());
    }

    #[test]
    fn cold_configuration_events_do_not_start_workspace_scans() {
        let mock = MockHost::install().with_capabilities(&["project.read"]);
        mock.set_project_root(Some(ROOT));
        let mut plugin = WebFormsPlugin::default();
        plugin.handle_events(
            &[Event::FilesChanged(openidea_plugin::FilesChanged {
                project: Some(ROOT.into()),
                modified: vec!["/Work/Web.config".into()],
                ..Default::default()
            })],
            &mock.invocation(),
        );
        assert!(plugin.scans.is_empty());
        assert!(mock.process_runs().is_empty());
    }

    #[test]
    fn configuration_events_scan_once_per_batch_and_keep_iis_discovery() {
        let mock = MockHost::install()
            .with_capabilities(&["project.read", "process:netfxdbg"]);
        mock.set_project_root(Some(ROOT));
        mock.on_process("netfxdbg", |args, _| {
            assert_eq!(args, ["inspect-app-host", "--project-root", ROOT]);
            Ok(openidea_plugin::ProcessOutput {
                status: Some(0),
                stdout: r#"[{"name":"Portal","configPath":"/external/applicationhost.config","bindings":[]}]"#.into(),
                stderr: String::new(),
            })
        });
        let mut plugin = WebFormsPlugin::default();
        plugin.scans.insert(ROOT.into(), WorkspaceScan::default());
        let events: Vec<_> = ["Portal.csproj", "Web.config", "applicationhost.config"]
            .into_iter()
            .map(|name| Event::FilesChanged(openidea_plugin::FilesChanged {
                project: Some(ROOT.into()),
                modified: vec![format!("{ROOT}/{name}")],
                ..Default::default()
            }))
            .collect();
        plugin.handle_events(&events, &mock.invocation());
        assert_eq!(mock.process_runs().len(), 1);
        assert_eq!(plugin.scans[ROOT].sites.len(), 1);
        assert_eq!(plugin.scans[ROOT].sites[0].name, "Portal");
    }

    #[test]
    fn project_close_cancels_queued_scan_and_drops_diagnostic_paths() {
        let mock = MockHost::install().with_capabilities(&["project.read"]);
        mock.set_project_root(Some(ROOT));
        let mut plugin = WebFormsPlugin::default();
        plugin.scans.insert(ROOT.into(), WorkspaceScan::default());
        plugin.dotnet_detection.insert(ROOT.into(), true);
        plugin.published_diagnostics.insert(
            normalize_windows_path(ROOT),
            BTreeSet::from(["/Work/Portal.cs".into()]),
        );
        plugin.handle_events(
            &[
                Event::FilesChanged(openidea_plugin::FilesChanged {
                    project: Some(ROOT.into()),
                    modified: vec!["/Work/Portal.csproj".into()],
                    ..Default::default()
                }),
                Event::ProjectClosed(ROOT.into()),
            ],
            &mock.invocation(),
        );
        assert!(plugin.scans.is_empty());
        assert!(plugin.dotnet_detection.is_empty());
        assert!(plugin.published_diagnostics.is_empty());
        assert!(mock.process_runs().is_empty());
    }
}
