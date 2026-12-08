use crate::webforms_lang::markup_path;
use openidea_plugin::project_view::{NativeNode, NodeKind, ProjectionKind, ProjectionNode};
use std::collections::BTreeMap;

pub fn group_webforms_children(
    parent: &NativeNode,
    children: &[NativeNode],
    enabled: bool,
) -> Option<Vec<ProjectionNode>> {
    if !enabled || parent.kind != NodeKind::Directory {
        return None;
    }
    let files: BTreeMap<_, _> = children
        .iter()
        .filter(|node| node.kind == NodeKind::File)
        .map(|node| (node.label.to_lowercase(), node))
        .collect();
    let mut groups: BTreeMap<&str, Vec<&NativeNode>> = BTreeMap::new();
    let mut nested = std::collections::BTreeSet::new();
    for node in children.iter().filter(|node| node.kind == NodeKind::File) {
        let name = node.label.to_lowercase();
        let owner = if name.starts_with("web.")
            && name.ends_with(".config")
            && name.len() > "web..config".len()
        {
            files.get("web.config")
        } else {
            let base = name.strip_suffix(".resx").or_else(|| markup_path(&name));
            base.filter(|base| *base != name && markup_path(base) == Some(*base))
                .and_then(|base| files.get(base))
        };
        if let Some(owner) = owner {
            groups.entry(owner.id.as_str()).or_default().push(node);
            nested.insert(node.id.as_str());
        }
    }
    if groups.is_empty() {
        return None;
    }
    let mut projection = Vec::new();
    for node in children {
        if nested.contains(node.id.as_str()) {
            continue;
        }
        if let Some(companions) = groups.get(node.id.as_str()) {
            let id = format!("wf:{}", node.label.to_lowercase());
            projection.push(ProjectionNode {
                id: id.clone(),
                parent: None,
                kind: ProjectionKind::VirtualFolder {
                    label: node.label.clone(),
                    icon: None,
                },
            });
            projection.push(existing(node, Some(id.clone())));
            projection.extend(
                companions
                    .iter()
                    .map(|child| existing(child, Some(id.clone()))),
            );
        } else {
            projection.push(existing(node, None));
        }
    }
    Some(projection)
}

fn existing(node: &NativeNode, parent: Option<String>) -> ProjectionNode {
    ProjectionNode {
        id: node.id.clone(),
        parent,
        kind: ProjectionKind::ExistingNode,
    }
}
