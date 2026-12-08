use openidea_plugin::syntax::{Fold, FoldKind, Highlight, Symbol, SymbolKind, Token};
use std::ops::Range;

pub fn markup_path(path: &str) -> Option<&str> {
    let lower = path.to_ascii_lowercase();
    let suffix = [".designer.cs", ".designer.vb", ".cs", ".vb"]
        .into_iter()
        .find(|suffix| lower.ends_with(suffix))
        .unwrap_or("");
    let end = path.len() - suffix.len();
    [".aspx", ".ascx", ".master", ".ashx", ".asmx"]
        .iter()
        .any(|ext| lower[..end].ends_with(ext))
        .then(|| &path[..end])
}

pub fn code_behind_candidates(path: &str) -> Vec<String> {
    let Some(base) = markup_path(path) else {
        return Vec::new();
    };
    let suffix = &path[base.len()..];
    let vb = suffix.to_ascii_lowercase().ends_with(".vb");
    let mut candidates = vec![base.to_owned()];
    for language in if vb { ["vb", "cs"] } else { ["cs", "vb"] } {
        candidates.push(format!("{base}.{language}"));
        candidates.push(format!("{base}.designer.{language}"));
    }
    candidates
}

pub fn next_code_behind_target(path: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    let mut candidates = code_behind_candidates(path);
    if candidates.len() == 5 {
        let current = candidates
            .iter()
            .position(|candidate| candidate.eq_ignore_ascii_case(path))?;
        candidates.rotate_left(current + 1);
        // Finish the current language's cycle before trying an alternate language.
        if current > 0 {
            candidates.retain(|candidate| {
                !candidate.ends_with(if candidates_language_is_vb(path) {
                    ".cs"
                } else {
                    ".vb"
                })
            });
        }
    }
    candidates
        .into_iter()
        .find(|candidate| !candidate.eq_ignore_ascii_case(path) && exists(candidate))
}

fn candidates_language_is_vb(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".vb")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    ServerComment,
    Comment,
    Directive,
    Code,
    Tag,
}

struct Element {
    kind: Kind,
    range: Range<usize>,
    body: Range<usize>,
    closed: bool,
}

fn elements(source: &str) -> impl Iterator<Item = Element> {
    let mut cursor = 0;
    std::iter::from_fn(move || {
        loop {
            let start = cursor + source[cursor..].find('<')?;
            let tail = &source[start..];
            let (kind, opening, closing) = if tail.starts_with("<%--") {
                (Kind::ServerComment, 4, "--%>")
            } else if tail.starts_with("<!--") {
                (Kind::Comment, 4, "-->")
            } else if tail.starts_with("<%@") {
                (Kind::Directive, 3, "%>")
            } else if tail.starts_with("<%") {
                (
                    Kind::Code,
                    if tail
                        .as_bytes()
                        .get(2)
                        .is_some_and(|byte| b"#:=\x24".contains(byte))
                    {
                        3
                    } else {
                        2
                    },
                    "%>",
                )
            } else if tail[1..]
                .trim_start_matches('/')
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
            {
                (Kind::Tag, 1, ">")
            } else {
                cursor = start + 1;
                continue;
            };
            let body_start = start + opening;
            let rest = &source[body_start..];
            let close = if kind == Kind::Tag {
                let mut quote = None;
                rest.char_indices().find_map(|(index, character)| {
                    match quote {
                        Some(current) if current == character => quote = None,
                        None if character == '>' => return Some(index),
                        None if matches!(character, '\'' | '"') => quote = Some(character),
                        _ => {}
                    }
                    None
                })
            } else {
                rest.find(closing)
            };
            let end = close.map_or(source.len(), |end| body_start + end);
            cursor = end + if close.is_some() { closing.len() } else { 0 };
            return Some(Element {
                kind,
                range: start..cursor,
                body: body_start..end,
                closed: close.is_some(),
            });
        }
    })
}

fn name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_:-.".contains(&byte)
}

fn skip_space(bytes: &[u8], mut start: usize, end: usize) -> usize {
    while start < end && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    start
}

fn name_range(source: &str, body: &Range<usize>) -> Range<usize> {
    let bytes = source.as_bytes();
    let start = skip_space(
        bytes,
        body.start + usize::from(source[body.clone()].starts_with('/')),
        body.end,
    );
    let length = bytes[start..body.end]
        .iter()
        .take_while(|byte| name_byte(**byte))
        .count();
    start..start + length
}

struct Attribute {
    name: Range<usize>,
    value: Option<Range<usize>>,
    quoted: bool,
}

fn attributes(source: &str, mut cursor: usize, end: usize) -> impl Iterator<Item = Attribute> {
    let bytes = source.as_bytes();
    std::iter::from_fn(move || {
        while cursor < end && !name_byte(bytes[cursor]) {
            cursor += 1;
        }
        if cursor == end {
            return None;
        }
        let start = cursor;
        while cursor < end && name_byte(bytes[cursor]) {
            cursor += 1;
        }
        let name = start..cursor;
        cursor = skip_space(bytes, cursor, end);
        if cursor == end || bytes[cursor] != b'=' {
            return Some(Attribute {
                name,
                value: None,
                quoted: false,
            });
        }
        cursor = skip_space(bytes, cursor + 1, end);
        if cursor == end {
            return Some(Attribute {
                name,
                value: None,
                quoted: false,
            });
        }
        let start = cursor;
        let quoted = matches!(bytes[cursor], b'\'' | b'"');
        if quoted {
            let delimiter = bytes[cursor];
            cursor += 1;
            while cursor < end && bytes[cursor] != delimiter {
                cursor += 1;
            }
            cursor += usize::from(cursor < end);
        } else {
            while cursor < end && !bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
        }
        Some(Attribute {
            name,
            value: Some(start..cursor),
            quoted,
        })
    })
}

fn attr_value(value: &str) -> &str {
    value.trim_matches(['\'', '"'])
}

fn token(tokens: &mut Vec<Token>, range: Range<usize>, kind: Highlight) {
    if !range.is_empty() {
        tokens.push(Token { range, kind });
    }
}

const KEYWORDS: &[&str] = &[
    "as", "bool", "break", "case", "class", "continue", "decimal", "double", "else", "false",
    "float", "for", "foreach", "if", "in", "int", "is", "long", "new", "null", "object", "return",
    "string", "switch", "this", "true", "using", "var", "void", "while",
];

fn code_tokens(source: &str, body: Range<usize>, tokens: &mut Vec<Token>) {
    let bytes = source.as_bytes();
    let mut cursor = body.start;
    while cursor < body.end {
        let start = cursor;
        let byte = bytes[cursor];
        cursor += 1;
        if matches!(byte, b'\'' | b'"') {
            while cursor < body.end {
                let current = bytes[cursor];
                cursor += 1;
                if current == byte {
                    break;
                }
                if current == b'\\' && cursor < body.end {
                    cursor += 1;
                }
            }
            token(tokens, start..cursor, Highlight::String);
        } else if byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii() {
            while cursor < body.end
                && (bytes[cursor].is_ascii_alphanumeric()
                    || bytes[cursor] == b'_'
                    || !bytes[cursor].is_ascii()
                    || byte.is_ascii_digit() && bytes[cursor] == b'.')
            {
                cursor += 1;
            }
            if byte.is_ascii_digit() {
                token(tokens, start..cursor, Highlight::Number);
            } else if KEYWORDS.contains(&&source[start..cursor]) {
                token(tokens, start..cursor, Highlight::Keyword);
            }
        }
    }
}

pub fn highlight_webforms(source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    for element in elements(source) {
        if matches!(element.kind, Kind::Comment | Kind::ServerComment) {
            token(&mut tokens, element.range, Highlight::Comment);
            continue;
        }
        let macro_tag = element.kind != Kind::Tag;
        if macro_tag {
            token(
                &mut tokens,
                element.range.start..element.body.start,
                Highlight::Macro,
            );
        }
        if element.kind == Kind::Code {
            code_tokens(source, element.body.clone(), &mut tokens);
        } else {
            let name = name_range(source, &element.body);
            let prefixed = source[name.clone()].contains(':');
            token(
                &mut tokens,
                name.clone(),
                if macro_tag {
                    Highlight::Keyword
                } else if prefixed {
                    Highlight::Type
                } else {
                    Highlight::Tag
                },
            );
            for attribute in attributes(source, name.end, element.body.end) {
                let runat = element.kind == Kind::Tag
                    && source[attribute.name.clone()].eq_ignore_ascii_case("runat");
                token(
                    &mut tokens,
                    attribute.name,
                    if runat {
                        Highlight::Keyword
                    } else {
                        Highlight::Attribute
                    },
                );
                if let Some(value) = attribute.value.filter(|_| attribute.quoted) {
                    let kind = if runat
                        && attr_value(&source[value.clone()]).eq_ignore_ascii_case("server")
                    {
                        Highlight::StringSpecial
                    } else {
                        Highlight::String
                    };
                    token(&mut tokens, value, kind);
                }
            }
        }
        if macro_tag && element.closed {
            token(
                &mut tokens,
                element.body.end..element.range.end,
                Highlight::Macro,
            );
        }
    }
    tokens
}

pub fn outline_webforms(source: &str) -> Vec<Symbol> {
    elements(source)
        .filter_map(|element| {
            if !matches!(element.kind, Kind::Directive | Kind::Tag)
                || source[element.body.clone()].starts_with('/')
            {
                return None;
            }
            let range = name_range(source, &element.body);
            let name = &source[range.clone()];
            let mut id = None;
            let mut server = name.contains(':');
            for attribute in attributes(source, range.end, element.body.end) {
                if let Some(value) = attribute.value {
                    let value = attr_value(&source[value]);
                    let key = &source[attribute.name];
                    if key.eq_ignore_ascii_case("id") {
                        id = Some(value);
                    }
                    if key.eq_ignore_ascii_case("runat") && value.eq_ignore_ascii_case("server") {
                        server = true;
                    }
                }
            }
            let label = if element.kind == Kind::Directive
                && ["page", "control", "master", "register"]
                    .iter()
                    .any(|directive| name.eq_ignore_ascii_case(directive))
            {
                format!("@{name}")
            } else if element.kind == Kind::Tag && server && name.eq_ignore_ascii_case("script") {
                "script runat=server".into()
            } else if element.kind == Kind::Tag && server {
                format!("{name}#{}", id?)
            } else {
                return None;
            };
            Some(Symbol {
                name: label,
                detail: None,
                kind: SymbolKind::Class,
                range: element.range,
                name_range: range,
                parent: None,
            })
        })
        .collect()
}

pub fn folding_webforms(source: &str) -> Vec<Fold> {
    let mut folds = Vec::new();
    let mut stack: Vec<(String, usize)> = Vec::new();
    let line_starts: Vec<_> = std::iter::once(0)
        .chain(source.match_indices('\n').map(|(index, _)| index + 1))
        .collect();
    let mut add = |start, end, kind| {
        let start_line = (line_starts.partition_point(|offset| *offset <= start) - 1) as u32;
        let end_line = (line_starts.partition_point(|offset| *offset <= end) - 1) as u32;
        if start_line < end_line {
            folds.push(Fold {
                start_line,
                end_line,
                kind,
            });
        }
    };
    for element in elements(source) {
        if element.kind == Kind::ServerComment {
            add(
                element.range.start,
                element.range.end - 1,
                FoldKind::Comment,
            );
        } else if element.kind == Kind::Tag {
            let name = source[name_range(source, &element.body)].to_ascii_lowercase();
            if !name.starts_with("asp:")
                && !["script", "style", "form", "table", "div"].contains(&name.as_str())
            {
                continue;
            }
            let body = &source[element.body];
            if body.starts_with('/') {
                if let Some(index) = stack.iter().rposition(|(open, _)| *open == name) {
                    add(stack[index].1, element.range.end - 1, FoldKind::Region);
                    stack.truncate(index);
                }
            } else if body.trim_end().ends_with('/') {
                add(element.range.start, element.range.end - 1, FoldKind::Region);
            } else {
                stack.push((name, element.range.start));
            }
        }
    }
    folds.sort_by_key(|fold| (fold.start_line, std::cmp::Reverse(fold.end_line)));
    folds
}
