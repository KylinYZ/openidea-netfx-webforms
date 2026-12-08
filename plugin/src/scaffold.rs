use crate::scanner::{WebFormsProject, basename, directory, join_path, normalize, normalize_windows_path, tags};
use crate::{WebFormsPlugin, command_argument};
use openidea_plugin::host::{self, Project};
use openidea_plugin::{
    Error, FileKind, Invocation, NotificationAction, NotificationLevel, PickItem,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    WebForm,
    UserControl,
    GenericHandler,
}

impl ItemKind {
    fn extension(self) -> &'static str {
        match self {
            Self::WebForm => "aspx",
            Self::UserControl => "ascx",
            Self::GenericHandler => "ashx",
        }
    }
}

fn is_keyword(name: &str) -> bool {
    const KEYWORDS: &str = "abstract as base bool break byte case catch char checked class const continue decimal default delegate do double else enum event explicit extern false finally fixed float for foreach goto if implicit in int interface internal is lock long namespace new null object operator out override params private protected public readonly ref return sbyte sealed short sizeof stackalloc static string struct switch this throw true try typeof uint ulong unchecked unsafe ushort using virtual void volatile while";
    KEYWORDS.split_ascii_whitespace().any(|keyword| keyword == name)
}

pub fn validate_item_name(raw: &str, kind: ItemKind) -> Result<String, Error> {
    let raw = raw.trim();
    let name = raw.rsplit_once('.').filter(|(_, ext)| ext.eq_ignore_ascii_case(kind.extension()))
        .map_or(raw, |(name, _)| name);
    if name.is_empty() || name.chars().count() > 128 || is_keyword(name)
        || !name.chars().next().is_some_and(|ch| ch == '_' || ch.is_alphabetic())
        || !name.chars().all(|ch| ch == '_' || ch.is_alphabetic() || ch.is_ascii_digit())
    {
        return Err(Error::Invalid("Use a C# identifier (up to 128 characters) as the WebForms item name.".into()));
    }
    Ok(name.into())
}

fn within(base: &str, target: &str) -> bool {
    let base = normalize_windows_path(base);
    let target = normalize_windows_path(target);
    target == base || target.starts_with(&format!("{}/", base.trim_end_matches('/')))
}

fn relative_dir(web_dir: &str, target_dir: &str) -> String {
    if !within(web_dir, target_dir) {
        return String::new();
    }
    let root = normalize(web_dir);
    let target = normalize(target_dir);
    let depth = root.split('/').filter(|part| !part.is_empty()).count();
    target.split('/').filter(|part| !part.is_empty()).skip(depth).collect::<Vec<_>>().join("\\")
}

fn sanitize_segment(segment: &str) -> String {
    let mut sanitized: String = segment.chars().map(|ch| {
        if ch == '_' || ch.is_alphabetic() || ch.is_ascii_digit() { ch } else { '_' }
    }).collect();
    if sanitized.starts_with(|ch: char| ch.is_ascii_digit()) || is_keyword(&sanitized) {
        sanitized.insert(0, '_');
    }
    sanitized
}

pub fn derive_namespace(root_namespace: &str, web_dir: &str, target_dir: &str) -> String {
    let relative = relative_dir(web_dir, target_dir);
    std::iter::once(root_namespace).filter(|name| !name.is_empty()).map(str::to_owned)
        .chain(relative.split('\\').filter(|part| !part.is_empty()).map(sanitize_segment))
        .collect::<Vec<_>>().join(".")
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScaffoldFile {
    pub name: String,
    pub content: String,
}

pub fn generate_item_files(kind: ItemKind, name: &str, namespace: &str) -> Vec<ScaffoldFile> {
    let markup = format!("{name}.{}", kind.extension());
    let inherited = format!("{namespace}.{name}");
    let (mut template, source) = match kind {
        ItemKind::WebForm => (
            format!("<%@ Page Language=\"C#\" AutoEventWireup=\"true\" CodeBehind=\"{markup}.cs\" Inherits=\"{inherited}\" %>\n<!DOCTYPE html>\n<html>\n<head runat=\"server\"><title>{name}</title></head>\n<body>\n    <form id=\"form1\" runat=\"server\"></form>\n</body>\n</html>\n"),
            format!("namespace {namespace}\n{{\n    public partial class {name} : System.Web.UI.Page\n    {{\n    }}\n}}\n"),
        ),
        ItemKind::UserControl => (
            format!("<%@ Control Language=\"C#\" AutoEventWireup=\"true\" CodeBehind=\"{markup}.cs\" Inherits=\"{inherited}\" %>\n"),
            format!("namespace {namespace}\n{{\n    public partial class {name} : System.Web.UI.UserControl\n    {{\n    }}\n}}\n"),
        ),
        ItemKind::GenericHandler => (
            format!("<%@ WebHandler Language=\"C#\" CodeBehind=\"{markup}.cs\" Class=\"{inherited}\" %>\n"),
            format!("using System.Web;\n\nnamespace {namespace}\n{{\n    public class {name} : IHttpHandler\n    {{\n        public bool IsReusable {{ get {{ return false; }} }}\n\n        public void ProcessRequest(HttpContext context)\n        {{\n            context.Response.ContentType = \"text/plain\";\n            context.Response.Write(\"{name}\");\n        }}\n    }}\n}}\n"),
        ),
    };
    if !template.is_ascii() {
        template.insert(0, '\u{feff}');
    }
    let mut files = vec![
        ScaffoldFile { name: markup.clone(), content: template },
        ScaffoldFile { name: format!("{markup}.cs"), content: source },
    ];
    if kind != ItemKind::GenericHandler {
        let fields = if kind == ItemKind::WebForm {
            "        protected global::System.Web.UI.HtmlControls.HtmlForm form1;\n"
        } else {
            ""
        };
        let content = format!("namespace {namespace}\n{{\n    public partial class {name}\n    {{\n{fields}    }}\n}}\n");
        files.push(ScaffoldFile { name: format!("{markup}.designer.cs"), content });
    }
    files
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn line_indent(text: &str, offset: usize) -> Option<(usize, &str)> {
    let start = text[..offset].rfind('\n').map_or(0, |newline| newline + 1);
    let indent = &text[start..offset];
    indent.bytes().all(|byte| matches!(byte, b' ' | b'\t')).then_some((start, indent))
}

#[derive(Default)]
struct ItemGroup<'a> {
    content_indent: Option<&'a str>,
    compile_indent: Option<&'a str>,
    compile_child_indent: Option<&'a str>,
    has_content: bool,
    has_compile: bool,
    conditioned: bool,
    close: usize,
}

pub fn register_items_in_csproj(csproj_xml: &str, rel_dir: &str, kind: ItemKind, name: &str) -> Result<String, Error> {
    let mut groups = Vec::new();
    let mut group = None::<ItemGroup<'_>>;
    let mut included = BTreeSet::new();
    let mut project_end = None;
    let mut project_indent = None;
    let mut compile = false;
    let mut depth: usize = 0;
    for tag in tags(csproj_xml) {
        if tag.closing {
            depth = depth.saturating_sub(1);
            if depth == 0 && tag.name == "Project" {
                project_end = Some(tag.offset);
            }
            if depth == 1 && tag.name == "ItemGroup" && let Some(mut group) = group.take() {
                group.close = tag.offset;
                groups.push(group);
            }
            if depth == 2 && tag.name == "Compile" {
                compile = false;
            }
            continue;
        }
        let indent = line_indent(csproj_xml, tag.offset).map(|(_, indent)| indent);
        if depth == 1 {
            project_indent = project_indent.or(indent);
            if tag.name == "ItemGroup" && !tag.empty {
                group = Some(ItemGroup { conditioned: tag.attr("Condition").is_some(), ..Default::default() });
            }
        }
        if depth == 2 && let Some(group) = &mut group && let Some(path) = tag.attr("Include") {
            match tag.name {
                "Content" => {
                    group.has_content = true;
                    group.content_indent = group.content_indent.or(indent);
                }
                "Compile" => {
                    group.has_compile = true;
                    group.compile_indent = group.compile_indent.or(indent);
                    compile = !tag.empty;
                }
                _ => {}
            }
            included.insert(normalize_windows_path(&path));
        }
        if depth == 3 && compile && let Some(group) = &mut group {
            group.compile_child_indent = group.compile_child_indent.or(indent);
        }
        depth += usize::from(!tag.empty);
    }
    let project_end = project_end.ok_or_else(|| Error::Invalid("The .csproj is missing </Project>.".into()))?;
    let newline = if csproj_xml.contains("\r\n") { "\r\n" } else { "\n" };
    let project_indent = project_indent.unwrap_or("  ");
    let unit = if project_indent.is_empty() { "  " } else { project_indent };
    let default_indent = format!("{project_indent}{unit}");
    let rel_dir = rel_dir.replace('/', "\\");
    let markup = format!("{name}.{}", kind.extension());
    let mut insertions = BTreeMap::<usize, String>::new();
    let mut new_group = String::new();
    let content_group = groups.iter().find(|group| group.has_content && !group.conditioned);
    let compile_group = groups.iter().find(|group| group.has_compile && !group.conditioned);
    for (index, suffix) in ["", ".cs", ".designer.cs"].into_iter().enumerate() {
        if index == 2 && kind == ItemKind::GenericHandler {
            break;
        }
        let path = format!("{}{markup}{suffix}", if rel_dir.is_empty() { String::new() } else { format!("{}\\", rel_dir.trim_matches('\\')) });
        if included.contains(&normalize_windows_path(&path)) {
            continue;
        }
        let path = xml_escape(&path);
        let group = if index == 0 { content_group } else { compile_group };
        let indent = group.and_then(|group| if index == 0 { group.content_indent } else { group.compile_indent })
            .unwrap_or(&default_indent);
        let item = if index == 0 {
            format!("{indent}<Content Include=\"{path}\" />{newline}")
        } else {
            let default_child = format!("{indent}{unit}");
            let child = group.and_then(|group| group.compile_child_indent).unwrap_or(&default_child);
            let subtype = if index == 1 && kind != ItemKind::GenericHandler {
                format!("{child}<SubType>ASPXCodeBehind</SubType>{newline}")
            } else {
                String::new()
            };
            format!("{indent}<Compile Include=\"{path}\">{newline}{child}<DependentUpon>{markup}</DependentUpon>{newline}{subtype}{indent}</Compile>{newline}")
        };
        if let Some(group) = group {
            insert_before_close(csproj_xml, &mut insertions, group.close, &item, project_indent, newline);
        } else {
            new_group.push_str(&item);
        }
    }
    if !new_group.is_empty() {
        let item = format!("{project_indent}<ItemGroup>{newline}{new_group}{project_indent}</ItemGroup>{newline}");
        insert_before_close(csproj_xml, &mut insertions, project_end, &item, "", newline);
    }
    let mut xml = csproj_xml.to_owned();
    for (offset, text) in insertions.into_iter().rev() {
        xml.insert_str(offset, &text);
    }
    Ok(xml)
}

fn insert_before_close(xml: &str, insertions: &mut BTreeMap<usize, String>, offset: usize, item: &str, indent: &str, newline: &str) {
    if let Some((start, _)) = line_indent(xml, offset) {
        insertions.entry(start).or_default().push_str(item);
    } else {
        let text = insertions.entry(offset).or_insert_with(|| newline.to_owned());
        if text.ends_with(indent) && !indent.is_empty() {
            text.truncate(text.len() - indent.len());
        }
        text.push_str(item);
        text.push_str(indent);
    }
}

fn target_directory(project: &Project, root: &str, path: &str) -> Result<String, Error> {
    let path = join_path(root, path.trim_start_matches("project:"));
    if project.stat(&path)?.kind == FileKind::Directory {
        Ok(path)
    } else {
        Ok(directory(&path).into())
    }
}

fn pick_project(projects: &[WebFormsProject]) -> Result<&WebFormsProject, Error> {
    match projects {
        [] => Err(Error::NotFound("No WebForms projects in this workspace.".into())),
        [web] => Ok(web),
        _ => {
            let items: Vec<_> = projects.iter().map(|web| {
                PickItem::new(&web.project_path, &web.name).description(&web.web_dir)
            }).collect();
            let selected = host::pick("Choose a WebForms project", &items)?.ok_or(Error::Cancelled)?;
            projects.iter().find(|web| web.project_path == selected).ok_or(Error::NotFound(selected))
        }
    }
}

fn check_scaffold_file(project: &Project, path: &str, file: &ScaffoldFile, resume: bool) -> Result<bool, Error> {
    if !project.exists(path)? {
        return Ok(false);
    }
    if resume && project.stat(path)?.kind == FileKind::File
        && project.read_bytes(path)? == file.content.as_bytes()
        && project.read_file(path)? == file.content
    {
        return Ok(true);
    }
    Err(Error::Invalid(format!(
        "{} already exists or was edited. Keep your changes and choose another item name, or restore the generated content before retrying.",
        basename(path)
    )))
}

fn write_scaffold_file(plugin: &mut WebFormsPlugin, project: &Project, path: &str, content: &str) -> Result<(), Error> {
    #[cfg(test)]
    if let Some(write) = &mut plugin.scaffold_write {
        return write(project, path, content);
    }
    #[cfg(not(test))]
    let _ = plugin;
    project.write_file(path, content)
}

pub fn run_new_webforms_item(plugin: &mut WebFormsPlugin, ctx: &Invocation, arg: Option<&str>) -> Result<(), Error> {
    let project = ctx.project().ok_or_else(|| Error::NotFound("Open a WebForms workspace first.".into()))?;
    let scan = plugin.scan(&project, false)?;
    let target = command_argument(arg, &["path", "targetDir"])
        .or_else(|| ctx.selected_paths().into_iter().next())
        .map(|path| target_directory(&project, &scan.project_root, &path)).transpose()?
        .or_else(|| ctx.editor().map(|editor| join_path(&scan.project_root, directory(&editor.path()))));
    let owner = target.as_ref().and_then(|target| {
        scan.projects.iter().filter(|web| within(&web.web_dir, target))
            .max_by_key(|web| normalize_windows_path(&web.web_dir).len())
    });
    let (web, target) = if let Some(web) = owner {
        (web, target.as_deref().unwrap_or(&web.web_dir))
    } else {
        let web = pick_project(&scan.projects)?;
        (web, web.web_dir.as_str())
    };
    let items = [PickItem::new("aspx", "Web Form (.aspx)"),
        PickItem::new("ascx", "User Control (.ascx)"), PickItem::new("ashx", "Generic Handler (.ashx)")];
    let choice = host::pick("New WebForms Item", &items)?.ok_or(Error::Cancelled)?;
    let kind = match choice.as_str() {
        "aspx" => ItemKind::WebForm,
        "ascx" => ItemKind::UserControl,
        "ashx" => ItemKind::GenericHandler,
        _ => return Err(Error::Invalid("Unknown WebForms item type.".into())),
    };
    let name = validate_item_name(&host::input("Enter WebForms item name", None)?.ok_or(Error::Cancelled)?, kind)?;
    let fallback = sanitize_segment(&web.name);
    let namespace = derive_namespace(web.root_namespace.as_deref().unwrap_or(&fallback), &web.web_dir, target);
    let files = generate_item_files(kind, &name, &namespace);
    let paths: Vec<_> = files.iter().map(|file| join_path(target, &file.name)).collect();
    let key = format!("scaffold:{}", serde_json::to_string(&[
        normalize_windows_path(&web.project_path), normalize_windows_path(&paths[0]),
    ]).map_err(|error| Error::Failed(error.to_string()))?);
    let recovery = host::storage::get(&key)?;
    if let Some(recovery) = &recovery {
        let saved: Vec<ScaffoldFile> = serde_json::from_str(recovery)
            .map_err(|error| Error::Failed(format!("Could not read the pending WebForms item creation: {error}")))?;
        if saved != files {
            return Err(Error::Invalid("A pending WebForms item has different generated content. Retry with its original project settings, or choose another item name.".into()));
        }
    }
    for (path, file) in paths.iter().zip(&files) {
        check_scaffold_file(&project, path, file, recovery.is_some())?;
    }
    let relative = relative_dir(&web.web_dir, target);
    register_items_in_csproj(&project.read_file(&web.project_path)?, &relative, kind, &name)?;
    if recovery.is_none() {
        let recovery = serde_json::to_string(&files).map_err(|error| Error::Failed(error.to_string()))?;
        host::storage::set(&key, &recovery)?;
    }
    let mut write = || -> Result<(), Error> {
        for (path, file) in paths.iter().zip(&files) {
            if !check_scaffold_file(&project, path, file, recovery.is_some())? {
                write_scaffold_file(plugin, &project, path, &file.content)?;
            }
        }
        for (path, file) in paths.iter().zip(&files) {
            if !check_scaffold_file(&project, path, file, true)? {
                return Err(Error::Invalid(format!("{} disappeared during creation. Retry the same WebForms item.", file.name)));
            }
        }
        let xml = project.read_file(&web.project_path)?;
        let updated = register_items_in_csproj(&xml, &relative, kind, &name)?;
        if updated != xml {
            if project.read_file(&web.project_path)? != xml {
                return Err(Error::Stale);
            }
            write_scaffold_file(plugin, &project, &web.project_path, &updated)?;
        }
        Ok(())
    };
    match write() {
        Err(Error::Denied(_)) => {
            let _ = host::notify_with_actions(NotificationLevel::Warning, "Write Permission Required",
                "Grant the optional 'project.write' permission, then retry New WebForms Item with the same folder, type, and name to finish creation.",
                &[NotificationAction::new("Open Permissions…", "open-plugin-permissions")]);
            return Err(Error::Denied("project.write".into()));
        }
        Err(error) => return Err(Error::Failed(format!(
            "WebForms item creation stopped: {error}. Retry New WebForms Item with the same folder, type, and name. Completed files will be checked and reused."
        ))),
        Ok(()) => {}
    }
    host::refresh_project_view("webforms-nested", None)?;
    host::open_editor(&paths[0], None)?;
    host::storage::delete(&key)?;
    host::notify(NotificationLevel::Info, "WebForms item created", &format!("Created {} in {}.", files[0].name, web.name));
    Ok(())
}
