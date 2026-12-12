use crate::scanner::{self, basename, directory, join_path, normalize, tags};
use openidea_plugin::host::{self, Project};
use openidea_plugin::views::{Body, Button, ListItem, TreeItem, View};
use openidea_plugin::{Error, FileKind, LogLevel};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};

pub const ID: &str = "webforms-solution-explorer";
const CANDIDATE_KIND: &str = "solution-candidate";

fn extension(path: &str) -> String {
    basename(path)
        .rsplit_once('.')
        .map_or("", |(_, ext)| ext)
        .to_ascii_lowercase()
}

pub(crate) fn is_entry(path: &str) -> bool {
    matches!(extension(path).as_str(), "sln" | "slnx" | "csproj")
}

/// Host-visible, normalized entry paths for the workspace picker. Like the host
/// search, this skips ignored files and is bounded to 1,024 results per pattern.
pub(crate) fn discover_entries(project: &Project) -> Result<Vec<String>, Error> {
    let root = project.root()?;
    let mut paths = BTreeSet::new();
    for pattern in [
        "**/*.sln",
        "**/*.SLN",
        "**/*.slnx",
        "**/*.SLNX",
        "**/*.csproj",
        "**/*.CSPROJ",
    ] {
        paths.extend(
            project
                .find_files(pattern, 1_024)?
                .into_iter()
                .map(|path| item_path(&root, &path)),
        );
    }
    Ok(paths.into_iter().collect())
}

/// SLNX folder names are virtual solution paths. Project paths remain relative
/// to the solution file, including projects nested inside a virtual folder.
fn parse_slnx(path: &str, content: &str) -> Result<Vec<scanner::SolutionItem>, Error> {
    let invalid =
        || Error::Invalid("Invalid SLNX structure. Check the solution XML and refresh.".into());
    let mut items = Vec::new();
    let mut folders = BTreeSet::new();
    let mut ancestors = Vec::new();
    let mut folder_stack: Vec<String> = Vec::new();
    let mut seen_root = false;
    for tag in tags(content) {
        if tag.closing {
            if ancestors.pop() != Some(tag.name) {
                return Err(invalid());
            }
            if tag.name == "Folder" {
                folder_stack.pop();
            }
            continue;
        }
        if ancestors.is_empty() {
            if tag.name != "Solution" || seen_root {
                return Err(invalid());
            }
            seen_root = true;
        }
        let solution_child = !ancestors.is_empty()
            && ancestors[0] == "Solution"
            && ancestors[1..].iter().all(|name| *name == "Folder");
        match tag.name {
            "Folder" if solution_child => {
                let name = tag
                    .attr("Name")
                    .filter(|name| literal(name))
                    .ok_or_else(invalid)?;
                let name = name.replace('\\', "/");
                if name.split('/').any(|part| matches!(part, "." | "..")) {
                    return Err(invalid());
                }
                let mut parent = if name.starts_with('/') {
                    String::new()
                } else {
                    folder_stack.last().cloned().unwrap_or_default()
                };
                for part in name.split('/').filter(|part| !part.is_empty()) {
                    let id = format!("{parent}/{part}");
                    if folders.insert(id.clone()) {
                        items.push(scanner::SolutionItem {
                            name: part.into(),
                            path: None,
                            guid: id.clone(),
                            folder: true,
                            parent_guid: (!parent.is_empty()).then(|| parent.clone()),
                        });
                    }
                    parent = id;
                }
                if parent.is_empty() {
                    return Err(invalid());
                }
                if !tag.empty {
                    folder_stack.push(parent);
                }
            }
            "Project" if solution_child => {
                let value = tag
                    .attr("Path")
                    .filter(|value| literal(value))
                    .ok_or_else(invalid)?;
                if extension(&value) == "csproj" {
                    let actual = item_path(directory(path), &value);
                    items.push(scanner::SolutionItem {
                        name: basename(&actual)
                            .rsplit_once('.')
                            .map_or(basename(&actual), |(name, _)| name)
                            .into(),
                        guid: format!("project:{actual}"),
                        path: Some(actual),
                        folder: false,
                        parent_guid: folder_stack.last().cloned(),
                    });
                }
            }
            _ => {}
        }
        if !tag.empty {
            ancestors.push(tag.name);
        }
    }
    if !seen_root || !ancestors.is_empty() {
        return Err(invalid());
    }
    Ok(items)
}

#[derive(Default)]
struct ProjectMetadata {
    sdk: bool,
    frameworks: BTreeSet<String>,
}

impl ProjectMetadata {
    fn parse(content: &str) -> Self {
        let mut metadata = Self::default();
        let mut ancestors = Vec::new();
        for tag in tags(content) {
            if tag.closing {
                if ancestors.pop() != Some(tag.name) {
                    break;
                }
                continue;
            }
            match ancestors.as_slice() {
                [] if tag.name == "Project" => metadata.sdk |= tag.attr("Sdk").is_some(),
                ["Project"] if tag.name == "Sdk" || tag.name == "Import" => {
                    metadata.sdk |= tag.name == "Sdk" && tag.attr("Name").is_some()
                        || tag.attr("Sdk").is_some();
                }
                ["Project", "PropertyGroup"]
                    if matches!(
                        tag.name,
                        "TargetFramework" | "TargetFrameworks" | "TargetFrameworkVersion"
                    ) =>
                {
                    if let Some(value) = scanner::property_text(tag.body) {
                        metadata.frameworks.extend(
                            value
                                .split(';')
                                .map(str::trim)
                                .filter(|value| literal(value))
                                .map(str::to_owned),
                        );
                    }
                }
                _ => {}
            }
            if !tag.empty {
                ancestors.push(tag.name);
            }
        }
        metadata
    }

    fn detail(&self) -> String {
        let kind = if self.sdk {
            "SDK-style C# project"
        } else {
            "C# project"
        };
        if self.frameworks.is_empty() {
            format!("{kind} · TFM unresolved in static metadata")
        } else {
            format!(
                "{kind} · Declared TFM {}",
                self.frameworks
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_slnx_project_paths() {
        let items = parse_slnx(
            "/Work/Debug.slnx",
            r#"<Solution>
                <Folder Name="/Tools" />
                <Project Path="src/Core/Core.csproj" />
            </Solution>"#,
        )
        .unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "Tools");
        assert!(items[0].folder);
        assert_eq!(items[1].name, "Core");
        assert_eq!(items[1].path.as_deref(), Some("/Work/src/Core/Core.csproj"));
    }

    #[test]
    fn parses_real_netfxdbg_slnx_entries() {
        let items = parse_slnx(
            "/Work/NetFxDbg.slnx",
            include_str!("../../debugger/NetFxDbg.slnx"),
        )
        .unwrap();
        let names: Vec<_> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "NetFxDbg.Core",
                "NetFxDbg.Engine",
                "NetFxDbg.Cli",
                "NetFxDbg.Tests"
            ]
        );
        assert!(
            items
                .iter()
                .all(|item| !item.folder && item.parent_guid.is_none())
        );
    }

    #[test]
    fn identifies_sdk_style_and_target_framework() {
        let metadata = ProjectMetadata::parse(
            r#"<Project Sdk="Microsoft.NET.Sdk">
                <PropertyGroup><TargetFramework>net8.0</TargetFramework></PropertyGroup>
            </Project>"#,
        );
        assert!(metadata.sdk);
        assert!(metadata.frameworks.contains("net8.0"));
        let imported = ProjectMetadata::parse(
            r#"<Project><Import Project="Sdk.props" Sdk="Microsoft.NET.Sdk" />
                <PropertyGroup><TargetFrameworks>net8.0;net9.0</TargetFrameworks></PropertyGroup></Project>"#,
        );
        assert!(imported.sdk);
        assert_eq!(
            imported.frameworks,
            BTreeSet::from(["net8.0".into(), "net9.0".into()])
        );
    }

    #[test]
    fn nests_sibling_webforms_files_using_metadata_before_name_fallback() {
        let items = project_items(
            "/Work/Web.csproj",
            r#"<Project><ItemGroup>
                <Content Include="Handler.ASHX" />
                <Content Include="Other.ashx" />
                <Compile Include="Handler.ashx.cs"><DependentUpon>Other.ashx</DependentUpon></Compile>
                <Compile Include="Handler.ashx.designer.cs" />
                <Compile Include="Handler.ashx.vb" DependentUpon="Missing.ashx" />
                <Compile Include="Renamed.cs" DependentUpon="Handler.ASHX" />
                <Compile Include="Orphan.ashx.cs" />
                <Compile Include="Missing.cs"><DependentUpon>Missing.ashx</DependentUpon></Compile>
                <Compile Include="Invalid.ashx.cs" DependentUpon="../Handler.ASHX" />
                <Content Include="Api.asmx" />
                <Compile Include="Api.asmx.cs" />
                <Content Include="Home.aspx" />
                <Compile Include="Home.aspx.cs" />
                <Compile Include="Home.aspx.designer.cs" />
                <Content Include="Layout.master" />
                <Compile Include="Layout.master.vb" />
                <Content Include="Widget.ascx" />
                <Compile Include="Widget.ascx.cs" />
                <Content Include="../Shared/Actual.ashx" Link="Linked.ashx" />
                <Compile Include="../Shared/Actual.cs" Link="Linked.ashx.cs" />
                <Compile Include="Self.cs" DependentUpon="Self.cs" />
            </ItemGroup></Project>"#,
        );
        let files: Vec<_> = items.files.iter().collect();
        let parents = file_parents(&files);
        for (child, expected) in [
            ("Handler.ashx.cs", Some("Other.ashx")),
            ("Handler.ashx.designer.cs", Some("Handler.ASHX")),
            ("Handler.ashx.vb", None),
            ("Renamed.cs", Some("Handler.ASHX")),
            ("Orphan.ashx.cs", None),
            ("Missing.cs", None),
            ("Invalid.ashx.cs", None),
            ("Api.asmx.cs", Some("Api.asmx")),
            ("Home.aspx.cs", Some("Home.aspx")),
            ("Home.aspx.designer.cs", Some("Home.aspx")),
            ("Layout.master.vb", Some("Layout.master")),
            ("Widget.ascx.cs", Some("Widget.ascx")),
            ("Linked.ashx.cs", Some("Linked.ashx")),
            ("Self.cs", None),
        ] {
            let index = files.iter().position(|file| file.logical == child).unwrap();
            assert_eq!(
                parents[index].map(|parent| files[parent].logical.as_str()),
                expected,
                "{child}"
            );
        }
    }

    #[test]
    fn collapsed_branches_keep_only_visible_nodes_and_targets() {
        use openidea_plugin::mock::MockHost;
        use std::fmt::Write;

        let mock = MockHost::install().with_capabilities(&["project.read", "editor.read"]);
        mock.set_project_root(Some("/Work"));
        let mut content = String::from("<Project><ItemGroup>");
        for index in 0..5_000 {
            write!(
                content,
                r#"<Compile Include="Pages/Hidden/Handler{index}.ashx.cs" />"#
            )
            .unwrap();
        }
        content.push_str(
            r#"<Content Include="Pages/Api.ashx" />
            <Compile Include="Shared/Actual.cs" Link="Pages/Api.ashx.cs" />
            <Content Include="Other/Api.ashx" />
            <Compile Include="Pages/Orphan.asmx.cs" />
            <Compile Include="Pages/Api.asmx.cs" />
            <Compile Include="CycleA.cs" DependentUpon="CycleB.cs" />
            <Compile Include="CycleB.cs" DependentUpon="CycleA.cs" />
            </ItemGroup></Project>"#,
        );
        mock.add_file("/Work/Web.csproj", &content);
        mock.add_file("/Work/Shared/Actual.cs", "// linked code");
        let project = mock.invocation().project().unwrap();
        let mut view = SolutionView::default();
        let render = |view: &mut SolutionView| {
            let Body::Tree(nodes) = view
                .render_for_entry(&project, Some("/Work/Web.csproj"))
                .body
            else {
                panic!("expected project tree");
            };
            nodes
        };
        let nodes = render(&mut view);
        assert_eq!(nodes.len(), 1);
        assert_eq!(view.targets.len(), 1);
        let project_key = nodes[0].key.clone();
        view.set_expanded(project_key.clone(), true);
        let nodes = render(&mut view);
        assert!(
            !nodes
                .iter()
                .any(|node| node.label == "Hidden" || node.label == "Api.ashx")
        );
        assert_eq!(view.targets.len(), 3); // Project, project file and visible cycle root.
        let pages = nodes
            .iter()
            .find(|node| node.label == "Pages")
            .unwrap()
            .key
            .clone();
        view.set_expanded(pages.clone(), true);
        let nodes = render(&mut view);
        assert!(nodes.iter().any(|node| node.label == "Hidden"));
        assert!(!nodes.iter().any(|node| node.label.starts_with("Handler")));
        assert!(nodes.iter().any(|node| node.label == "Orphan.asmx.cs"));
        assert!(nodes.iter().any(|node| node.label == "Api.asmx.cs"));
        assert!(!nodes.iter().any(|node| node.label == "Api.ashx.cs"));
        let api = nodes
            .iter()
            .find(|node| node.label == "Api.ashx")
            .unwrap()
            .key
            .clone();
        assert_eq!(
            nodes
                .iter()
                .find(|node| node.key == api)
                .unwrap()
                .icon
                .as_deref(),
            Some("file-webforms")
        );
        let visible_targets = view.targets.len();
        let hidden = nodes
            .iter()
            .find(|node| node.label == "Hidden")
            .unwrap()
            .key
            .clone();
        view.set_expanded(hidden.clone(), true);
        let expanded = render(&mut view);
        assert_eq!(
            expanded
                .iter()
                .filter(|node| node.label.starts_with("Handler"))
                .count(),
            5_000
        );
        assert_eq!(view.targets.len(), visible_targets + 5_000);
        view.set_expanded(hidden, false);
        render(&mut view);
        assert_eq!(view.targets.len(), visible_targets);
        view.set_expanded(api.clone(), true);
        let nodes = render(&mut view);
        let linked = nodes
            .iter()
            .find(|node| node.label == "Api.ashx.cs")
            .unwrap();
        assert_eq!(linked.parent.as_deref(), Some(api.as_str()));
        assert_eq!(linked.icon.as_deref(), Some("file-csharp"));
        assert_eq!(linked.detail.as_deref(), Some("Linked file"));
        assert_eq!(view.targets[&linked.key], "/Work/Shared/Actual.cs");
        view.activate(&project, &linked.key).unwrap();
        assert_eq!(
            host::open_editors().unwrap()[0].path,
            "/Work/Shared/Actual.cs"
        );
        view.set_expanded(api.clone(), false);
        render(&mut view);
        assert_eq!(view.targets.len(), visible_targets);
        view.set_expanded(project_key, false);
        assert_eq!(render(&mut view).len(), 1);
        assert_eq!(view.targets.len(), 1);
    }
}

#[derive(Default)]
pub struct SolutionView {
    expanded: BTreeMap<String, bool>,
    targets: BTreeMap<String, String>,
    entries: Option<Vec<String>>,
    checked_for_auto_reveal: bool,
}

#[derive(Default)]
struct ProjectItems {
    files: BTreeSet<ProjectFile>,
    references: BTreeSet<ProjectReference>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ReferenceKind {
    Project,
    Assembly,
    Package,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct ProjectReference {
    kind: ReferenceKind,
    include: String,
    metadata: Option<String>,
}

struct ProjectInclude<'a> {
    name: &'a str,
    include: String,
    link: Option<String>,
    dependent_upon: Option<String>,
    reference_metadata: Option<String>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct ProjectFile {
    logical: String,
    actual: String,
    linked: bool,
    dependent_upon: Option<String>,
}

fn companion_parent(name: &str) -> Option<&str> {
    let (stem, code) = name.rsplit_once('.')?;
    if !matches!(code.to_ascii_lowercase().as_str(), "cs" | "vb") {
        return None;
    }
    let stem = match stem.rsplit_once('.') {
        Some((parent, marker)) if marker.eq_ignore_ascii_case("designer") => parent,
        _ => stem,
    };
    matches!(
        extension(stem).as_str(),
        "aspx" | "ascx" | "master" | "ashx" | "asmx"
    )
    .then_some(stem)
}

/// Called for siblings in one logical directory, including linked files.
/// An explicit but unresolved declaration leaves the file visible on its own.
fn file_parents(files: &[&ProjectFile]) -> Vec<Option<usize>> {
    let mut names = BTreeMap::<String, Vec<usize>>::new();
    for (index, file) in files.iter().enumerate() {
        names
            .entry(basename(&file.logical).to_ascii_lowercase())
            .or_default()
            .push(index);
    }
    files
        .iter()
        .enumerate()
        .map(|(index, file)| {
            let name = file
                .dependent_upon
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .or_else(|| companion_parent(basename(&file.logical)))?;
            // A declaration cannot move a file to another directory.
            if !literal(name) || name.contains(['/', '\\']) {
                return None;
            }
            let candidates = names.get(&name.to_ascii_lowercase())?;
            let exact: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|&candidate| basename(&files[candidate].logical) == name)
                .collect();
            let candidates = if exact.is_empty() { candidates } else { &exact };
            match candidates.as_slice() {
                [parent] if *parent != index => Some(*parent),
                _ => None,
            }
        })
        .collect()
}

fn file_icon(logical: &str) -> &'static str {
    match extension(logical).as_str() {
        "cs" => "file-csharp",
        "vb" => "file-code",
        "aspx" | "ascx" | "master" | "ashx" | "asmx" => "file-webforms",
        "sln" | "slnx" => "file-dotnet-solution",
        "csproj" => "file-csharp-project",
        "html" | "htm" | "xhtml" => "file-html",
        "xml" | "config" | "resx" => "file-xml",
        "json" => "file-json",
        "css" => "file-css",
        _ => "file",
    }
}

fn literal(value: &str) -> bool {
    !value.is_empty()
        && !value.contains(['*', '?', '%'])
        && !value.contains("$(")
        && !value.contains("@(")
}

fn project_items(path: &str, content: &str) -> ProjectItems {
    let mut items = ProjectItems::default();
    let mut ancestors = Vec::new();
    let mut current = None;
    // Only direct item metadata belongs to the declaration. Targets and imports
    // are outside the static project item model shown by this view.
    for tag in tags(content) {
        if tag.closing {
            if ancestors.pop() != Some(tag.name) {
                break;
            }
            if let ["Project", "ItemGroup"] = ancestors.as_slice()
                && let Some(item) = current.take()
            {
                add_project_item(&mut items, path, item);
            }
            continue;
        }
        match ancestors.as_slice() {
            ["Project", "ItemGroup"] => {
                if let Some(include) = tag.attr("Include") {
                    let item = ProjectInclude {
                        name: tag.name,
                        include,
                        link: tag.attr("Link").filter(|value| !value.trim().is_empty()),
                        dependent_upon: tag.attr("DependentUpon"),
                        reference_metadata: match tag.name {
                            "Reference" => tag.attr("HintPath"),
                            "ProjectReference" => tag.attr("Name"),
                            "PackageReference" => tag.attr("Version"),
                            _ => None,
                        },
                    };
                    if tag.empty {
                        add_project_item(&mut items, path, item);
                    } else {
                        current = Some(item);
                    }
                }
            }
            ["Project", "ItemGroup", _] if !tag.empty => {
                if let Some(item) = current.as_mut() {
                    match (item.name, tag.name) {
                        (_, "Link") => item.link = scanner::property_text(tag.body),
                        (_, "DependentUpon") => {
                            item.dependent_upon = scanner::property_text(tag.body);
                        }
                        ("Reference", "HintPath")
                        | ("ProjectReference", "Name")
                        | ("PackageReference", "Version") => {
                            item.reference_metadata = scanner::property_text(tag.body);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        if !tag.empty {
            ancestors.push(tag.name);
        }
    }
    items
}

fn add_project_item(items: &mut ProjectItems, path: &str, item: ProjectInclude<'_>) {
    for value in item
        .include
        .split(';')
        .map(str::trim)
        .filter(|part| literal(part))
    {
        let kind = match item.name {
            "ProjectReference" => ReferenceKind::Project,
            "Reference" => ReferenceKind::Assembly,
            "PackageReference" => ReferenceKind::Package,
            "Compile"
            | "Content"
            | "None"
            | "EmbeddedResource"
            | "Resource"
            | "AdditionalFiles"
            | "Page"
            | "ApplicationDefinition" => {
                let logical = match &item.link {
                    Some(link) if literal(link) => normalize(link),
                    Some(_) => continue,
                    None => normalize(value),
                };
                // An absolute or parent-relative Include without Link has no
                // project-relative directory to display in the tree.
                let logical = if logical.starts_with('/')
                    || logical.starts_with("../")
                    || logical.as_bytes().get(1) == Some(&b':')
                {
                    basename(&logical).to_owned()
                } else {
                    logical
                };
                if !logical.is_empty() && logical != ".." {
                    items.files.insert(ProjectFile {
                        logical,
                        actual: item_path(directory(path), value),
                        linked: item.link.is_some(),
                        dependent_upon: item.dependent_upon.clone(),
                    });
                }
                continue;
            }
            _ => return,
        };
        items.references.insert(ProjectReference {
            kind,
            include: value.to_owned(),
            metadata: item.reference_metadata.clone(),
        });
    }
}

fn item_path(base: &str, path: &str) -> String {
    normalize(&join_path(base, path))
}

// The host clips keys at 1 KiB. Hash the tuple so long paths and nested folders
// still have short, stable keys, scoped to their solution/project occurrence.
fn key(parent: &str, kind: &str, id: &str) -> String {
    let mut hash = DefaultHasher::new();
    (parent, kind, id).hash(&mut hash);
    format!("{kind}:{:016x}", hash.finish())
}

fn expansion_storage_key(root: &str) -> String {
    format!("solution-expansion:{}", crate::dotnet_root_identity(root))
}

pub(crate) fn saved_entry(project: &Project, root: &str) -> Result<Option<String>, Error> {
    let stored = match host::storage::get(&crate::dotnet_entry_key(root)) {
        Ok(stored) => stored,
        Err(Error::Denied(_)) => None,
        Err(error) => return Err(error),
    };
    let Some(path) = stored.filter(|path| is_entry(path)) else {
        return Ok(None);
    };
    match project.stat(&path) {
        Ok(stat) if stat.kind == FileKind::File => Ok(Some(path)),
        Ok(_) | Err(Error::NotFound(_)) | Err(Error::Invalid(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

impl SolutionView {
    pub(crate) fn restore(root: &str) -> Self {
        let expanded = match host::storage::get(&expansion_storage_key(root)) {
            Ok(Some(snapshot)) => serde_json::from_str(&snapshot).unwrap_or_default(),
            Ok(None) | Err(Error::Denied(_)) => BTreeMap::new(),
            Err(error) => {
                host::log(
                    LogLevel::Warn,
                    &format!("Could not restore Solution Explorer expansion: {error}"),
                );
                BTreeMap::new()
            }
        };
        Self {
            expanded,
            ..Self::default()
        }
    }

    fn entries(&mut self, project: &Project) -> Result<&[String], Error> {
        if self.entries.is_none() {
            self.entries = Some(discover_entries(project)?);
        }
        Ok(self.entries.as_deref().unwrap_or_default())
    }

    pub(crate) fn invalidate_entries(&mut self) {
        self.entries = None;
    }

    pub(crate) fn reveal_for_workspace(
        &mut self,
        project: &Project,
        root: &str,
    ) -> Result<(), Error> {
        if !self.checked_for_auto_reveal {
            if saved_entry(project, root)?.is_some() || !self.entries(project)?.is_empty() {
                host::reveal_view(ID)?;
            }
            self.checked_for_auto_reveal = true;
        }
        Ok(())
    }

    pub(crate) fn render_for_entry(&mut self, project: &Project, selected: Option<&str>) -> View {
        self.targets.clear();
        let body = match self.body(project, selected) {
            Ok(Body::Tree(tree)) if tree.is_empty() => Body::Message(
                "No .sln, .slnx or .csproj files found. Open a folder containing a .NET solution or project and refresh."
                    .into(),
            ),
            Ok(body) => body,
            Err(error) => Body::Message(format!(
                "Could not load solution entry: {error}. Check workspace access and refresh."
            )),
        };
        View::new(body).button(Button::new("refresh", "Refresh").icon("refresh"))
    }

    fn set_expanded(&mut self, key: String, expanded: bool) -> bool {
        self.expanded.insert(key, expanded) != Some(expanded)
    }

    pub(crate) fn update_expansion(&mut self, root: &str, key: String, expanded: bool) {
        if !self.set_expanded(key, expanded) {
            return;
        }
        let saved = serde_json::to_string(&self.expanded)
            .map_err(|error| Error::Failed(error.to_string()))
            .and_then(|snapshot| host::storage::set(&expansion_storage_key(root), &snapshot));
        if let Err(error) = saved
            && !matches!(error, Error::Denied(_))
        {
            host::log(
                LogLevel::Warn,
                &format!("Could not save Solution Explorer expansion: {error}"),
            );
        }
    }

    pub fn activate(&self, project: &Project, key: &str) -> Result<(), Error> {
        let Some(path) = self.targets.get(key) else {
            return Ok(());
        };
        if project.stat(path)?.kind != FileKind::File {
            return Err(Error::Invalid(format!("'{path}' is not a file.")));
        }
        host::open_editor(path, None)
    }

    pub(crate) fn candidate(
        &mut self,
        project: &Project,
        event_key: &str,
    ) -> Result<Option<String>, Error> {
        if event_key.split_once(':').map(|(kind, _)| kind) != Some(CANDIDATE_KIND) {
            return Ok(None);
        }
        // The host can retain the list after reclaiming the plugin instance.
        self.entries(project)?
            .iter()
            .find(|path| extension(path) != "csproj" && key("", CANDIDATE_KIND, path) == event_key)
            .cloned()
            .map(Some)
            .ok_or_else(|| Error::NotFound("The solution is no longer available.".into()))
    }

    fn branch(&self, item: TreeItem, default: bool) -> TreeItem {
        let expanded = self.expanded.get(&item.key).copied().unwrap_or(default);
        item.expandable(expanded)
    }

    fn body(&mut self, project: &Project, selected: Option<&str>) -> Result<Body, Error> {
        let root = project.root()?;
        let paths = if let Some(selected) = selected {
            if !matches!(extension(selected).as_str(), "sln" | "slnx" | "csproj") {
                return Err(Error::Invalid(
                    "Choose a .sln, .slnx or .csproj file.".into(),
                ));
            }
            vec![item_path(&root, selected)]
        } else {
            let entries = self.entries(project)?;
            let has_solution = entries.iter().any(|path| extension(path) != "csproj");
            entries
                .iter()
                .filter(|path| !has_solution || extension(path) != "csproj")
                .cloned()
                .collect()
        };
        if paths.len() > 1 && extension(&paths[0]) != "csproj" {
            let detail = if crate::services::is_chinese_locale() {
                "双击选定此解决方案"
            } else {
                "Double-click to select this solution"
            };
            return Ok(Body::List(
                paths
                    .iter()
                    .map(|path| {
                        ListItem::new(&key("", CANDIDATE_KIND, path), basename(path))
                            .icon("file-dotnet-solution")
                            .detail(detail)
                    })
                    .collect(),
            ));
        }
        let mut tree = Vec::new();
        for path in paths {
            if extension(&path) == "csproj" {
                let project_key = key("", "project", &path);
                self.add_project(
                    &mut tree,
                    project,
                    TreeItem::new(&project_key, basename(&path)).icon("module"),
                    &path,
                );
                continue;
            }
            let solution_key = key("", "solution", &path);
            let node = TreeItem::new(&solution_key, basename(&path)).icon("file-dotnet-solution");
            let node = self.branch(node, true);
            if !node.expanded {
                tree.push(node);
                continue;
            }
            let items = project.read_file(&path).and_then(|text| {
                if extension(&path) == "slnx" {
                    parse_slnx(&path, &text)
                } else {
                    Ok(scanner::parse_sln(&path, &text).items)
                }
            });
            match items {
                Ok(items) => {
                    if items.is_empty() {
                        tree.push(node.detail("No C# projects or solution folders"));
                    } else {
                        tree.push(node);
                        self.solution_children(&mut tree, project, &solution_key, &items);
                    }
                }
                Err(error) => tree.push(node.detail(&format!("Cannot read solution: {error}"))),
            }
        }
        Ok(Body::Tree(tree))
    }

    fn solution_children(
        &mut self,
        tree: &mut Vec<TreeItem>,
        project: &Project,
        root: &str,
        items: &[scanner::SolutionItem],
    ) {
        let mut ids = BTreeMap::new();
        let mut unique = Vec::new();
        for item in items {
            let guid = item.guid.to_ascii_lowercase();
            if let std::collections::btree_map::Entry::Vacant(entry) = ids.entry(guid.clone()) {
                entry.insert(unique.len());
                unique.push((guid, item));
            }
        }
        let mut children = vec![Vec::new(); unique.len()];
        let mut queue = VecDeque::new();
        for (index, (_, item)) in unique.iter().enumerate() {
            let parent = item
                .parent_guid
                .as_ref()
                .and_then(|id| ids.get(id))
                .copied();
            match parent.filter(|&parent| unique[parent].1.folder) {
                Some(parent) => children[parent].push(index),
                None => queue.push_back((index, root.to_owned(), true)),
            }
        }
        let mut emitted = vec![false; unique.len()];
        let mut fallback = 0;
        loop {
            let (index, parent, visible) = if let Some(next) = queue.pop_front() {
                next
            } else {
                // A cycle has no root. Attach its first remaining node to
                // the solution and emit each item at most once.
                while fallback < emitted.len() && emitted[fallback] {
                    fallback += 1;
                }
                if fallback == emitted.len() {
                    break;
                }
                (fallback, root.to_owned(), true)
            };
            if std::mem::replace(&mut emitted[index], true) {
                continue;
            }
            let (guid, item) = &unique[index];
            let item_key = key(root, "item", guid);
            if !visible {
                queue.extend(
                    children[index]
                        .iter()
                        .map(|&child| (child, item_key.clone(), false)),
                );
                continue;
            }
            let node = TreeItem::new(&item_key, &item.name).parent(&parent);
            if let Some(path) = &item.path {
                self.add_project(tree, project, node.icon("module"), &normalize(path));
            } else {
                let node = node.icon("folder");
                let has_children = children[index].iter().any(|&child| !emitted[child]);
                let node = if has_children {
                    self.branch(node, false)
                } else {
                    node
                };
                let expanded = node.expanded;
                tree.push(node);
                queue.extend(
                    children[index]
                        .iter()
                        .map(|&child| (child, item_key.clone(), expanded)),
                );
            }
        }
    }

    fn add_project(
        &mut self,
        tree: &mut Vec<TreeItem>,
        project: &Project,
        node: TreeItem,
        path: &str,
    ) {
        let mut node = self.branch(node, false);
        let project_key = node.key.clone();
        self.targets.insert(project_key.clone(), path.into());
        if !node.expanded {
            tree.push(node);
            return;
        }
        let content = match project.read_file(path) {
            Ok(content) => content,
            Err(error) => {
                tree.push(node);
                tree.push(
                    TreeItem::new(&key(&project_key, "error", ""), "Cannot read project file")
                        .parent(&project_key)
                        .detail(&format!("{error}. Check the project path and refresh.")),
                );
                return;
            }
        };
        let metadata = ProjectMetadata::parse(&content);
        node = node.detail(&metadata.detail());
        tree.push(node);
        let items = project_items(path, &content);
        self.add_dependencies(tree, &project_key, path, &items.references);
        self.add_files(tree, &project_key, &items.files);
        let project_file = key(&project_key, "file", basename(path));
        self.targets.insert(project_file.clone(), path.into());
        tree.push(
            TreeItem::new(&project_file, basename(path))
                .parent(&project_key)
                .icon("file-csharp-project"),
        );
    }

    fn add_files(
        &mut self,
        tree: &mut Vec<TreeItem>,
        project_key: &str,
        items: &BTreeSet<ProjectFile>,
    ) {
        let mut folders = BTreeSet::new();
        let mut groups = BTreeMap::<String, Vec<&ProjectFile>>::new();
        for file in items {
            let mut parent = project_key.to_owned();
            let mut parts = file.logical.split('/').peekable();
            while let Some(part) = parts.next() {
                if parts.peek().is_none() {
                    groups.entry(parent).or_default().push(file);
                    break;
                }
                let folder = key(&parent, "folder", part);
                let expanded = self.expanded.get(&folder).copied().unwrap_or(false);
                if folders.insert(folder.clone()) {
                    tree.push(
                        TreeItem::new(&folder, part)
                            .parent(&parent)
                            .icon("folder")
                            .expandable(expanded),
                    );
                }
                if !expanded {
                    break;
                }
                parent = folder;
            }
        }
        for (parent, files) in groups {
            self.add_file_siblings(tree, project_key, &parent, &files);
        }
    }

    fn add_file_siblings(
        &mut self,
        tree: &mut Vec<TreeItem>,
        project_key: &str,
        directory_key: &str,
        files: &[&ProjectFile],
    ) {
        let keys: Vec<_> = files
            .iter()
            .map(|file| {
                key(
                    &key(project_key, "file", &file.logical),
                    "target",
                    &file.actual,
                )
            })
            .collect();
        let parents = file_parents(files);
        let mut children = vec![Vec::new(); files.len()];
        let mut queue = VecDeque::new();
        for (index, parent) in parents.iter().enumerate() {
            match parent {
                Some(parent) => children[*parent].push(index),
                None => queue.push_back((index, directory_key.to_owned(), true)),
            }
        }
        let mut emitted = vec![false; files.len()];
        let mut fallback = 0;
        loop {
            let (index, parent, visible) = if let Some(next) = queue.pop_front() {
                next
            } else {
                // Malformed cyclic metadata must not hide files permanently.
                while fallback < files.len() && emitted[fallback] {
                    fallback += 1;
                }
                if fallback == files.len() {
                    break;
                }
                (fallback, directory_key.to_owned(), true)
            };
            if std::mem::replace(&mut emitted[index], true) {
                continue;
            }
            let file = files[index];
            let file_key = &keys[index];
            let mut expanded = false;
            if visible && !self.targets.contains_key(file_key) {
                let mut node = TreeItem::new(file_key, basename(&file.logical))
                    .parent(&parent)
                    .icon(file_icon(&file.logical));
                if file.linked {
                    node = node.detail("Linked file");
                }
                if children[index].iter().any(|&child| !emitted[child]) {
                    node = self.branch(node, false);
                    expanded = node.expanded;
                }
                self.targets.insert(file_key.clone(), file.actual.clone());
                tree.push(node);
            }
            queue.extend(
                children[index]
                    .iter()
                    .map(|&child| (child, file_key.clone(), visible && expanded)),
            );
        }
    }

    fn add_dependencies(
        &mut self,
        tree: &mut Vec<TreeItem>,
        project_key: &str,
        path: &str,
        references: &BTreeSet<ProjectReference>,
    ) {
        if references.is_empty() {
            return;
        }
        let refs = key(project_key, "references", "");
        let node = self.branch(
            TreeItem::new(&refs, "Dependencies")
                .parent(project_key)
                .icon("library"),
            false,
        );
        let expanded = node.expanded;
        tree.push(node);
        if !expanded {
            return;
        }
        for (kind, label, icon) in [
            (ReferenceKind::Project, "Project References", "module"),
            (ReferenceKind::Assembly, "Assemblies", "library"),
            (ReferenceKind::Package, "NuGet Packages", "package"),
        ] {
            let mut entries = references
                .iter()
                .filter(|reference| reference.kind == kind)
                .peekable();
            if entries.peek().is_none() {
                continue;
            }
            let group = key(&refs, "group", label);
            let node = self.branch(TreeItem::new(&group, label).parent(&refs).icon(icon), false);
            let expanded = node.expanded;
            tree.push(node);
            if !expanded {
                continue;
            }
            for reference in entries {
                let value = &reference.include;
                let metadata = reference
                    .metadata
                    .as_deref()
                    .filter(|value| !value.is_empty());
                let (name, detail) = match kind {
                    ReferenceKind::Project => {
                        let filename = basename(value);
                        let stem = filename.rsplit_once('.').map_or(filename, |(stem, _)| stem);
                        (metadata.unwrap_or(stem), None)
                    }
                    ReferenceKind::Assembly => {
                        let mut identity = value.split(',');
                        let name = identity.next().unwrap_or(value).trim();
                        let version =
                            identity.find_map(|part| part.trim().strip_prefix("Version="));
                        (name, metadata.or(version))
                    }
                    ReferenceKind::Package => (value.as_str(), metadata),
                };
                let reference_key = key(
                    &key(&group, "reference", value),
                    "item",
                    metadata.unwrap_or_default(),
                );
                let mut node = TreeItem::new(&reference_key, name)
                    .parent(&group)
                    .icon(icon);
                if let Some(detail) = detail {
                    node = node.detail(detail);
                }
                if kind == ReferenceKind::Project {
                    self.targets
                        .insert(reference_key, item_path(directory(path), value));
                }
                tree.push(node);
            }
        }
    }
}
