use crate::scanner::{join_path, normalize_windows_path};
use openidea_plugin::{Diagnostic, Position, Range, Severity};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub struct ParsedDiagnostic {
    pub file: String,
    pub diagnostic: Diagnostic,
}

pub fn parse_msbuild_line(line: &str, base_dir: &str) -> Option<ParsedDiagnostic> {
    let (location, details) = line.trim().split_once("):")?;
    let (file, coordinates) = location.rsplit_once('(')?;
    let file = file.trim();
    let file = file.split_once('>').map_or(file, |(prefix, path)| {
        if prefix.bytes().all(|byte| byte.is_ascii_digit()) { path.trim() } else { file }
    });
    if file.is_empty() {
        return None;
    }
    let mut positions = [0; 4];
    let mut count = 0;
    for coordinate in coordinates.split(',') {
        *positions.get_mut(count)? = coordinate.trim().parse::<u32>().ok()?.checked_sub(1)?;
        count += 1;
    }
    if !matches!(count, 1 | 2 | 4) {
        return None;
    }
    let start = Position::new(positions[0], positions[1]);
    let end = if count == 4 { Position::new(positions[2], positions[3]) } else { start };
    let (kind, details) = details.trim_start().split_once(' ')?;
    let severity = match kind {
        "error" => Severity::Error,
        "warning" => Severity::Warning,
        _ => return None,
    };
    let (code, message) = details.split_once(':')?;
    let code = code.trim();
    if code.is_empty() || code.contains(char::is_whitespace) {
        return None;
    }
    let message = message.trim();
    let message = message.strip_suffix(']').and_then(|text| text.rsplit_once(" ["))
        .filter(|(_, path)| path.to_ascii_lowercase().ends_with("proj"))
        .map_or(message, |(text, _)| text.trim_end());
    Some(ParsedDiagnostic {
        file: join_path(base_dir, file),
        diagnostic: Diagnostic {
            range: Range::new(start, end),
            severity,
            message: message.into(),
            code: Some(code.into()),
            source: Some("MSBuild".into()),
            unnecessary: false,
            deprecated: false,
            related: Vec::new(),
        },
    })
}

pub fn parse_msbuild_output(output: &str, base_dir: &str) -> BTreeMap<String, Vec<Diagnostic>> {
    let mut grouped: BTreeMap<String, (String, Vec<Diagnostic>)> = BTreeMap::new();
    for parsed in output.lines().filter_map(|line| parse_msbuild_line(line, base_dir)) {
        let (_, items) = grouped.entry(normalize_windows_path(&parsed.file))
            .or_insert_with(|| (parsed.file, Vec::new()));
        if !items.contains(&parsed.diagnostic) {
            items.push(parsed.diagnostic);
        }
    }
    grouped.into_values().collect()
}

pub(crate) fn publish_build_diagnostics(
    plugin: &mut crate::WebFormsPlugin,
    root: &str,
    base_dir: &str,
    output: &str,
) {
    let root = normalize_windows_path(root);
    let prefix = format!("{}/", root.trim_end_matches('/'));
    let tracked = plugin.published_diagnostics.entry(root).or_default();
    let old_by_key: BTreeMap<_, _> = tracked.iter()
        .map(|path| (normalize_windows_path(path), path.clone())).collect();
    let mut current = std::collections::BTreeSet::new();
    for (path, items) in parse_msbuild_output(output, base_dir) {
        let key = normalize_windows_path(&path);
        if key.starts_with(&prefix) {
            let path = old_by_key.get(&key).unwrap_or(&path);
            current.insert(path.clone());
            if openidea_plugin::host::publish_diagnostics(path, &items).is_ok() {
                tracked.insert(path.clone());
            }
        }
    }
    tracked.retain(|path| current.contains(path) || openidea_plugin::host::publish_diagnostics(path, &[]).is_err());
}
