use openidea_plugin::Error;
use openidea_plugin::host::{self, Command, Project, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebFormsProject {
    pub name: String,
    pub project_path: String,
    pub web_dir: String,
    pub target_framework: Option<String>,
    pub iis_url: Option<String>,
    pub port: Option<u16>,
    pub use_64_bit_iis_express: Option<bool>,
    pub has_before_build_transform: bool,
    pub before_build_warning: Option<String>,
    pub assembly_name: Option<String>,
    pub root_namespace: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteBinding {
    pub protocol: String,
    pub binding_information: String,
    pub port: Option<u16>,
    pub host: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppHostSite {
    pub name: String,
    pub config_path: String,
    pub physical_path: String,
    pub bindings: Vec<SiteBinding>,
    pub physical_path_mismatch: bool,
    pub expected_dir: Option<String>,
    pub mismatch_warning: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SolutionItem {
    pub name: String,
    pub path: Option<String>,
    pub guid: String,
    pub folder: bool,
    pub parent_guid: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SolutionInfo {
    pub path: String,
    pub name: String,
    pub project_paths: Vec<String>,
    #[serde(skip)]
    pub items: Vec<SolutionItem>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceScan {
    pub project_root: String,
    pub solutions: Vec<SolutionInfo>,
    pub projects: Vec<WebFormsProject>,
    pub sites: Vec<AppHostSite>,
}

pub fn basename(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
}

pub fn directory(path: &str) -> &str {
    path.rfind(['/', '\\']).map_or("", |offset| {
        let root = offset == 0 || (offset == 2 && path.as_bytes()[1] == b':');
        &path[..offset + usize::from(root)]
    })
}

fn absolute(path: &str) -> bool {
    path.starts_with(['/', '\\']) || path.as_bytes().get(1) == Some(&b':')
}

pub(crate) fn normalize(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    let path = if let Some(rest) = path
        .strip_prefix("//?/UNC/")
        .or_else(|| path.strip_prefix("//?/unc/"))
    {
        format!("//{rest}")
    } else {
        path.strip_prefix("//?/").unwrap_or(&path).to_owned()
    };
    let (prefix, rest, floor) = if let Some(rest) = path.strip_prefix("//") {
        ("//", rest, 2)
    } else if let Some(rest) = path.strip_prefix('/') {
        ("/", rest, 0)
    } else if path.as_bytes().get(1..3) == Some(b":/") {
        (&path[..3], &path[3..], 0)
    } else {
        ("", path.as_str(), 0)
    };
    let mut parts = Vec::new();
    for part in rest
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
    {
        if part != ".." {
            parts.push(part);
        } else if parts.len() > floor && parts.last() != Some(&"..") {
            parts.pop();
        } else if prefix.is_empty() {
            parts.push(part);
        }
    }
    format!("{prefix}{}", parts.join("/"))
}

pub fn normalize_windows_path(path: &str) -> String {
    normalize(path).to_lowercase()
}

pub fn join_path(base: &str, path: &str) -> String {
    let joined = if absolute(path) || base.is_empty() {
        path.to_owned()
    } else {
        format!("{}/{path}", base.trim_end_matches(['/', '\\']))
    };
    let clean = normalize(&joined);
    if joined.contains('\\') {
        clean.replace('/', "\\")
    } else {
        clean
    }
}

pub fn parse_sln(sln_path: &str, content: &str) -> SolutionInfo {
    let mut items: Vec<_> = content
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let line = line.trim_start().strip_prefix("Project(")?;
            let fields: Vec<_> = line.split('"').skip(1).step_by(2).collect();
            let [kind, name, path, guid, ..] = fields.as_slice() else {
                return None;
            };
            let folder = kind.eq_ignore_ascii_case("{2150E333-8FDC-42A3-9474-1A3956D46DE8}");
            (folder || path.to_ascii_lowercase().ends_with(".csproj")).then(|| SolutionItem {
                name: (*name).into(),
                path: (!folder).then(|| join_path(directory(sln_path), path)),
                guid: (*guid).into(),
                folder,
                parent_guid: None,
            })
        })
        .collect();
    let mut nested = BTreeMap::new();
    let mut in_nested_projects = false;
    for line in content.lines().map(str::trim) {
        if let Some((section, _)) = line.split_once('=')
            && section.trim_start().starts_with("GlobalSection(")
        {
            in_nested_projects = section.trim_end() == "GlobalSection(NestedProjects)";
            continue;
        }
        if line == "EndGlobalSection" || line == "EndGlobal" {
            in_nested_projects = false;
        }
        if !in_nested_projects {
            continue;
        }
        let Some((child, parent)) = line.split_once('=') else {
            continue;
        };
        let (child, parent) = (child.trim(), parent.trim());
        if child.starts_with('{')
            && child.ends_with('}')
            && parent.starts_with('{')
            && parent.ends_with('}')
        {
            nested.insert(child.to_ascii_lowercase(), parent.to_ascii_lowercase());
        }
    }
    for item in &mut items {
        item.parent_guid = nested.get(&item.guid.to_ascii_lowercase()).cloned();
    }
    let project_paths = items.iter().filter_map(|item| item.path.clone()).collect();
    SolutionInfo {
        path: sln_path.into(),
        name: stem(sln_path).into(),
        project_paths,
        items,
    }
}

fn stem(path: &str) -> &str {
    let name = basename(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn decode_xml(value: &str) -> String {
    let mut parts = value.split('&');
    let mut output = String::with_capacity(value.len());
    output.push_str(parts.next().unwrap_or_default());
    for entity in parts {
        if let Some((code, rest)) = entity.split_once(';') {
            let decoded = match code {
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "lt" => Some('<'),
                "gt" => Some('>'),
                _ => code
                    .strip_prefix("#x")
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .or_else(|| code.strip_prefix('#')?.parse().ok())
                    .and_then(char::from_u32),
            };
            if let Some(character) = decoded {
                output.push(character);
                output.push_str(rest);
                continue;
            }
        }
        output.push('&');
        output.push_str(entity);
    }
    output
}

fn after_comment(comment: &str) -> &str {
    comment.split_once("-->").map_or("", |(_, tail)| tail)
}

pub(crate) fn property_text(body: &str) -> Option<String> {
    let (value, mut next) = body.split_once('<')?;
    if !next.starts_with("!--") {
        let value = value.trim();
        return (!value.is_empty()).then(|| decode_xml(value));
    }
    let mut value = value.to_owned();
    while let Some(comment) = next.strip_prefix("!--") {
        let tail = after_comment(comment);
        let Some((text, rest)) = tail.split_once('<') else {
            return None;
        };
        value.push_str(text);
        next = rest;
    }
    let value = value.trim();
    (!value.is_empty()).then(|| decode_xml(value))
}

#[derive(Debug)]
pub(crate) struct XmlTag<'a> {
    pub(crate) name: &'a str,
    attributes: &'a str,
    pub(crate) body: &'a str,
    pub(crate) closing: bool,
    pub(crate) empty: bool,
    pub(crate) offset: usize,
}

impl XmlTag<'_> {
    pub(crate) fn attr(&self, key: &str) -> Option<String> {
        let mut input = self.attributes.trim();
        while let Some(end) =
            input.find(|character: char| character.is_whitespace() || character == '=')
        {
            let name = &input[..end];
            let quoted = input[end..].trim_start().strip_prefix('=')?.trim_start();
            let quote = quoted
                .chars()
                .next()
                .filter(|character| matches!(character, '\'' | '"'))?;
            let (value, rest) = quoted[1..].split_once(quote)?;
            if name.eq_ignore_ascii_case(key) {
                return Some(decode_xml(value));
            }
            input = rest.trim_start();
        }
        None
    }
}

pub(crate) fn tags(content: &str) -> impl Iterator<Item = XmlTag<'_>> {
    let mut rest = content.trim_start_matches('\u{feff}');
    std::iter::from_fn(move || {
        loop {
            let start = &rest[memchr::memchr(b'<', rest.as_bytes())? + 1..];
            if let Some(comment) = start.strip_prefix("!--") {
                rest = after_comment(comment);
                continue;
            }
            let mut tail = start;
            let end = loop {
                let offset = memchr::memchr3(b'>', b'\'', b'"', tail.as_bytes())?;
                let delimiter = tail.as_bytes()[offset];
                if delimiter == b'>' {
                    break start.len() - tail.len() + offset;
                }
                let after = &tail[offset + 1..];
                tail = &after[memchr::memchr(delimiter, after.as_bytes())? + 1..];
            };
            let source = start[..end].trim();
            rest = &start[end + 1..];
            if source.starts_with(['!', '?']) {
                continue;
            }
            let name = source.trim_start_matches('/');
            let length = name
                .find(|character: char| character.is_whitespace() || character == '/')
                .unwrap_or(name.len());
            return Some(XmlTag {
                name: name[..length].rsplit(':').next()?,
                attributes: &name[length..],
                body: rest,
                closing: source.starts_with('/'),
                empty: source.ends_with('/'),
                offset: content.len() - start.len() - 1,
            });
        }
    })
}

fn contains_ascii_case_insensitive(text: &str, needle: &str) -> bool {
    text.as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

pub fn url_port(url: &str) -> Option<u16> {
    let (scheme, remainder) = url.split_once("://")?;
    let default = match scheme.to_ascii_lowercase().as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = remainder
        .split(['/', '?', '#'])
        .next()
        .filter(|host| !host.is_empty())?;
    let explicit = if authority.starts_with('[') {
        authority.split_once(']')?.1.strip_prefix(':')
    } else {
        authority.rsplit_once(':').map(|(_, port)| port)
    };
    explicit.map_or(Some(default), |port| {
        port.parse().ok().filter(|port| *port > 0)
    })
}

pub fn parse_csproj(
    path: &str,
    content: &str,
    has_sibling_web_config: bool,
) -> Option<WebFormsProject> {
    let mut project_type_guids = None;
    let mut target_framework = None;
    let mut iis_url = None;
    let mut use_64_bit = None;
    let mut assembly_name = None;
    let mut root_namespace = None;
    let mut before_build = false;
    let mut transform = false;
    for tag in tags(content) {
        let name = tag.name;
        if name.eq_ignore_ascii_case("target") {
            before_build = !tag.closing
                && !tag.empty
                && tag
                    .attr("Name")
                    .is_some_and(|name| name.eq_ignore_ascii_case("BeforeBuild"));
        } else if !tag.closing && before_build && !transform {
            transform = name.eq_ignore_ascii_case("transformxml")
                || [
                    "copy",
                    "move",
                    "delete",
                    "WriteLinesToFile",
                    "xmlpoke",
                    "exec",
                ]
                .iter()
                .any(|task| name.eq_ignore_ascii_case(task))
                    && contains_ascii_case_insensitive(tag.attributes, "web.config");
        }
        if tag.closing || tag.empty {
            continue;
        }
        let property = if name.eq_ignore_ascii_case("ProjectTypeGuids") {
            &mut project_type_guids
        } else if name.eq_ignore_ascii_case("TargetFrameworkVersion") {
            &mut target_framework
        } else if name.eq_ignore_ascii_case("IISUrl") {
            &mut iis_url
        } else if name.eq_ignore_ascii_case("Use64BitIISExpress") {
            &mut use_64_bit
        } else if name.eq_ignore_ascii_case("AssemblyName") {
            &mut assembly_name
        } else if name.eq_ignore_ascii_case("RootNamespace") {
            &mut root_namespace
        } else {
            continue;
        };
        if property.is_none() {
            *property = property_text(tag.body);
        }
    }
    let has_guid = project_type_guids.is_some_and(|value| {
        value.split(';').any(|guid| {
            guid.trim()
                .eq_ignore_ascii_case("{349C5851-65DF-11DA-9384-00065B846F21}")
        })
    });
    if !(has_guid
        || has_sibling_web_config
            && target_framework
                .as_ref()
                .is_some_and(|value| value.starts_with("v4.") || value.starts_with("V4.")))
    {
        return None;
    }
    let use_64_bit_iis_express = use_64_bit.and_then(|value| {
        if value.eq_ignore_ascii_case("true") {
            Some(true)
        } else if value.eq_ignore_ascii_case("false") {
            Some(false)
        } else {
            None
        }
    });
    Some(WebFormsProject {
        name: stem(path).into(),
        project_path: path.into(),
        web_dir: directory(path).into(),
        port: iis_url.as_deref().and_then(url_port),
        iis_url,
        target_framework,
        use_64_bit_iis_express,
        has_before_build_transform: transform,
        before_build_warning: transform
            .then(|| "BeforeBuild can modify Web.config. Use Safe Build to skip this hook.".into()),
        assembly_name,
        root_namespace,
    })
}

fn binding(protocol: String, information: String) -> SiteBinding {
    let parts = information.rsplitn(3, ':').collect::<Vec<_>>();
    let port = parts
        .get(1)
        .and_then(|part| part.parse::<u16>().ok())
        .filter(|port| *port > 0);
    let host = (parts.len() == 3 && !parts[0].is_empty()).then(|| parts[0].to_owned());
    let url = port
        .filter(|_| matches!(protocol.as_str(), "http" | "https"))
        .map(|port| {
            let address = parts
                .get(2)
                .copied()
                .filter(|ip| !matches!(*ip, "" | "*" | "0.0.0.0" | "[::]"))
                .unwrap_or("localhost");
            format!(
                "{}://{}:{port}",
                protocol,
                host.as_deref().unwrap_or(address)
            )
        });
    SiteBinding {
        protocol,
        binding_information: information,
        port,
        host,
        url,
    }
}

pub fn parse_applicationhost_config(path: &str, content: &str) -> Vec<AppHostSite> {
    let mut sites = Vec::new();
    let mut current = None::<AppHostSite>;
    let mut in_sites = false;
    let mut root_app = false;
    for tag in tags(content) {
        match tag.name.to_ascii_lowercase().as_str() {
            "sites" => in_sites = !tag.closing && !tag.empty,
            "site" if in_sites && tag.closing => sites.extend(current.take()),
            "site" if in_sites => {
                current = tag.attr("name").map(|name| AppHostSite {
                    name,
                    config_path: path.into(),
                    ..Default::default()
                });
                root_app = false;
                if tag.empty {
                    sites.extend(current.take());
                }
            }
            "application" => {
                root_app = !tag.closing && !tag.empty && tag.attr("path").as_deref() == Some("/")
            }
            "virtualdirectory"
                if root_app && !tag.closing && tag.attr("path").as_deref() == Some("/") =>
            {
                if let Some(site) = current.as_mut() {
                    site.physical_path = tag.attr("physicalPath").unwrap_or_default();
                }
            }
            "binding" if !tag.closing => {
                if let (Some(site), Some(protocol), Some(info)) = (
                    current.as_mut(),
                    tag.attr("protocol"),
                    tag.attr("bindingInformation"),
                ) {
                    site.bindings.push(binding(protocol, info));
                }
            }
            _ => {}
        }
    }
    sites
}

pub fn validate_sites_against_projects(sites: &mut [AppHostSite], projects: &[WebFormsProject]) {
    for site in sites {
        let physical = normalize_windows_path(&site.physical_path);
        let score = |project: &WebFormsProject| {
            if physical == normalize_windows_path(&project.web_dir) {
                return 4;
            }
            if site.name.eq_ignore_ascii_case(&project.name)
                || site.name.eq_ignore_ascii_case(basename(&project.web_dir))
            {
                return 3;
            }
            if !physical.is_empty()
                && basename(&physical).eq_ignore_ascii_case(basename(&project.web_dir))
            {
                return 2;
            }
            u8::from(
                project.port.is_some()
                    && site
                        .bindings
                        .iter()
                        .any(|binding| binding.port == project.port),
            )
        };
        let best = projects.iter().map(score).max().unwrap_or(0);
        let mut matches = projects
            .iter()
            .filter(|project| best > 0 && score(project) == best);
        let matched = matches.next().filter(|_| matches.next().is_none());
        site.expected_dir = matched.map(|project| project.web_dir.clone());
        site.physical_path_mismatch = !physical.is_empty() && best < 4 && matched.is_some();
        site.mismatch_warning = site.physical_path_mismatch.then(|| {
            format!(
                "Site {} points to {}; the workspace project is at {}.",
                site.name,
                site.physical_path,
                site.expected_dir.as_deref().unwrap_or_default()
            )
        });
    }
}

fn read_cli_sites(value: &Value, inherited: &str, sites: &mut Vec<AppHostSite>) {
    if let Some(entries) = value.as_array() {
        for entry in entries {
            read_cli_sites(entry, inherited, sites);
        }
        return;
    }
    let config = value["configPath"].as_str().unwrap_or(inherited);
    if let Some(entries) = value.get("sites") {
        read_cli_sites(entries, config, sites);
        return;
    }
    if let Some(name) = value["name"].as_str() {
        let bindings = value["bindings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let protocol = item["protocol"]
                    .as_str()
                    .or_else(|| {
                        item["url"]
                            .as_str()?
                            .split_once("://")
                            .map(|(scheme, _)| scheme)
                    })
                    .unwrap_or("http");
                let information = item
                    .as_str()
                    .or_else(|| item["bindingInformation"].as_str())
                    .or_else(|| item["address"].as_str());
                let mut result = binding(protocol.into(), information.unwrap_or_default().into());
                result.url = item["url"].as_str().map(str::to_owned).or(result.url);
                result.port = item["port"]
                    .as_u64()
                    .and_then(|port| u16::try_from(port).ok())
                    .filter(|port| *port > 0)
                    .or(result.port)
                    .or_else(|| result.url.as_deref().and_then(url_port));
                result.host = item["host"].as_str().map(str::to_owned).or(result.host);
                (information.is_some() || result.port.is_some() || result.url.is_some())
                    .then_some(result)
            })
            .collect();
        sites.push(AppHostSite {
            name: name.into(),
            config_path: config.into(),
            physical_path: value["physicalPath"].as_str().unwrap_or_default().into(),
            bindings,
            ..Default::default()
        });
    }
}

pub fn scan_workspace(project: &Project) -> WorkspaceScan {
    scan_workspace_with_task(project, None).unwrap_or_default()
}

pub fn scan_workspace_with_task(
    project: &Project,
    task: Option<&Task>,
) -> Result<WorkspaceScan, Error> {
    let owned = task
        .is_none()
        .then(|| host::begin_task("Scanning WebForms projects…", true));
    let task = task.or(owned.as_ref()).unwrap();
    let mut step = 0;
    let mut tick = |message: &str| {
        if task.is_cancelled() {
            return Err(Error::Cancelled);
        }
        task.report(step, None, Some(message));
        step += 1;
        Ok(())
    };
    let root = project.root()?;
    tick("Finding solutions…")?;
    let solutions: Vec<_> = project
        .find_files("**/*.sln", 64)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|path| {
            let path = join_path(&root, &path);
            Some(parse_sln(&path, &project.read_file(&path).ok()?))
        })
        .collect();
    tick("Finding C# projects…")?;
    let paths: BTreeMap<_, _> = project
        .find_files("**/*.csproj", 256)
        .unwrap_or_default()
        .into_iter()
        .map(|path| join_path(&root, &path))
        .chain(
            solutions
                .iter()
                .flat_map(|solution| solution.project_paths.iter().cloned()),
        )
        .map(|path| (normalize_windows_path(&path), path))
        .collect();
    let mut projects = Vec::new();
    for path in paths.values() {
        tick(basename(path))?;
        if let Ok(content) = project.read_file(path) {
            projects.extend(parse_csproj(
                path,
                &content,
                project
                    .exists(&join_path(directory(path), "Web.config"))
                    .unwrap_or(false),
            ));
        }
    }
    let mut sites = Vec::new();
    let mut found = false;
    let paths: BTreeMap<_, _> = [join_path(&root, ".vs/config/applicationhost.config")]
        .into_iter()
        .chain(solutions.iter().flat_map(|solution| {
            let config = format!(".vs/{}/config/applicationhost.config", solution.name);
            [
                join_path(directory(&solution.path), &config),
                join_path(&root, &config),
            ]
        }))
        .map(|path| (normalize_windows_path(&path), path))
        .collect();
    for path in paths.values() {
        tick("Probing applicationhost.config…")?;
        if let Ok(content) = project.read_file(path) {
            found = true;
            sites.extend(parse_applicationhost_config(path, &content));
        }
    }
    if !found {
        tick("Discovering IIS Express configuration…")?;
        match host::run_command(
            &Command::new("netfxdbg").args(&["inspect-app-host", "--project-root", &root]),
            Some(project),
            None,
        ) {
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Ok(result) if result.status == Some(0) => {
                if let Ok(value) = serde_json::from_str(&result.stdout) {
                    read_cli_sites(&value, "", &mut sites);
                }
            }
            _ => {}
        }
    }
    if task.is_cancelled() {
        return Err(Error::Cancelled);
    }
    validate_sites_against_projects(&mut sites, &projects);
    Ok(WorkspaceScan {
        project_root: root,
        solutions,
        projects,
        sites,
    })
}
