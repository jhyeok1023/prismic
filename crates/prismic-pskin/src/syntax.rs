//! `.pskin`(KDL v2) 텍스트와 스킨 문서 노드 사이의 변환.

use kdl::{KdlDocument, KdlEntry, KdlNode, KdlValue};

use crate::tree::{Diagnostic, Loc, Node, Prop, Value};

/// KDL v2 텍스트를 노드 목록으로 읽는다. `file`은 오류 위치에 넣을 `SourceFiles` 인덱스다.
///
/// # Errors
///
/// KDL 문법 오류, 타입 주석(`(ty)`), null, `i64` 범위 밖 정수.
pub fn parse(text: &str, file: u32) -> Result<Vec<Node>, Vec<Diagnostic>> {
    let lines = LineIndex::new(text);
    let document = KdlDocument::parse_v2(text).map_err(|error| {
        error
            .diagnostics
            .iter()
            .map(|diagnostic| {
                let message = diagnostic
                    .message
                    .clone()
                    .or_else(|| diagnostic.help.clone())
                    .unwrap_or_else(|| "KDL syntax error".to_owned());
                Diagnostic::new(lines.loc(file, diagnostic.span.offset()), message)
            })
            .collect::<Vec<_>>()
    })?;
    let mut errors = Vec::new();
    let nodes = convert_document(&document, &lines, file, &mut errors);
    if errors.is_empty() {
        Ok(nodes)
    } else {
        Err(errors)
    }
}

/// 노드 목록을 KDL v2 텍스트로 쓴다. `parse`로 다시 읽으면 같은 노드가 나온다(위치 제외).
pub fn write(nodes: &[Node]) -> String {
    let mut document = KdlDocument::new();
    document.nodes_mut().extend(nodes.iter().map(to_kdl_node));
    document.autoformat();
    document.to_string()
}

fn to_kdl_node(node: &Node) -> KdlNode {
    let mut out = KdlNode::new(node.name.as_str());
    for arg in &node.args {
        out.push(KdlEntry::new(to_kdl_value(arg)));
    }
    for prop in &node.props {
        out.push(KdlEntry::new_prop(
            prop.name.as_str(),
            to_kdl_value(&prop.value),
        ));
    }
    if !node.children.is_empty() {
        let children = out.ensure_children();
        children
            .nodes_mut()
            .extend(node.children.iter().map(to_kdl_node));
    }
    out
}

fn to_kdl_value(value: &Value) -> KdlValue {
    match value {
        Value::Int(value) => KdlValue::Integer(i128::from(*value)),
        Value::Float(value) => KdlValue::Float(*value),
        Value::Bool(value) => KdlValue::Bool(*value),
        Value::Str(value) => KdlValue::String(value.clone()),
    }
}

fn convert_document(
    document: &KdlDocument,
    lines: &LineIndex,
    file: u32,
    errors: &mut Vec<Diagnostic>,
) -> Vec<Node> {
    document
        .nodes()
        .iter()
        .map(|node| convert_node(node, lines, file, errors))
        .collect()
}

fn convert_node(
    node: &KdlNode,
    lines: &LineIndex,
    file: u32,
    errors: &mut Vec<Diagnostic>,
) -> Node {
    let loc = lines.loc(file, node.span().offset());
    if node.ty().is_some() {
        errors.push(Diagnostic::new(loc, "type annotations are not used"));
    }
    let mut out = Node {
        name: node.name().value().to_owned(),
        loc,
        ..Node::default()
    };
    for entry in node.entries() {
        let entry_loc = lines.loc(file, entry.span().offset());
        if entry.ty().is_some() {
            errors.push(Diagnostic::new(entry_loc, "type annotations are not used"));
        }
        let Some(value) = convert_value(entry.value(), entry_loc, errors) else {
            continue;
        };
        match entry.name() {
            Some(name) => out.props.push(Prop {
                name: name.value().to_owned(),
                value,
                loc: entry_loc,
            }),
            None => out.args.push(value),
        }
    }
    if let Some(children) = node.children() {
        out.children = convert_document(children, lines, file, errors);
    }
    out
}

fn convert_value(value: &KdlValue, loc: Loc, errors: &mut Vec<Diagnostic>) -> Option<Value> {
    match value {
        KdlValue::String(text) => Some(Value::Str(text.clone())),
        KdlValue::Integer(number) => match i64::try_from(*number) {
            Ok(number) => Some(Value::Int(number)),
            Err(_) => {
                errors.push(Diagnostic::new(loc, "integer out of range"));
                None
            }
        },
        KdlValue::Float(number) => Some(Value::Float(*number)),
        KdlValue::Bool(flag) => Some(Value::Bool(*flag)),
        KdlValue::Null => {
            errors.push(Diagnostic::new(loc, "#null is not used"));
            None
        }
    }
}

/// 바이트 오프셋을 줄·열로 바꾼다. 열은 글자(char) 단위다.
struct LineIndex<'a> {
    text: &'a str,
    line_starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    fn new(text: &'a str) -> Self {
        let line_starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(index, _)| index + 1))
            .collect();
        Self { text, line_starts }
    }

    fn loc(&self, file: u32, offset: usize) -> Loc {
        let offset = offset.min(self.text.len());
        let line_index = self
            .line_starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        let line_start = self.line_starts[line_index];
        let column = self
            .text
            .get(line_start..offset)
            .map_or(0, |prefix| prefix.chars().count());
        Loc {
            file,
            line: u32::try_from(line_index + 1).unwrap_or(u32::MAX),
            column: u32::try_from(column + 1).unwrap_or(u32::MAX),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip_locs(nodes: &mut [Node]) {
        for node in nodes {
            node.loc = Loc::default();
            for prop in &mut node.props {
                prop.loc = Loc::default();
            }
            strip_locs(&mut node.children);
        }
    }

    #[test]
    fn reads_values_and_children() {
        let nodes = parse(
            "pskin version=1 screen=play width=1920\noption \"판정 위치\" { choice \"위\"; choice 가운데 }\nsprite x=1.5 on=#true",
            0,
        )
        .unwrap();
        assert_eq!(nodes.len(), 3);
        assert_eq!(
            nodes[0].get("screen").unwrap().value,
            Value::Str("play".into())
        );
        assert_eq!(nodes[0].get("width").unwrap().value, Value::Int(1920));
        assert_eq!(nodes[1].args, vec![Value::Str("판정 위치".into())]);
        assert_eq!(nodes[1].children[1].args, vec![Value::Str("가운데".into())]);
        assert_eq!(nodes[2].get("x").unwrap().value, Value::Float(1.5));
        assert_eq!(nodes[2].get("on").unwrap().value, Value::Bool(true));
    }

    #[test]
    fn locations_count_characters() {
        let nodes = parse("option \"판정\" {\n    choice \"위\"\n}\n  sprite x=1", 3).unwrap();
        assert_eq!(
            nodes[0].loc,
            Loc {
                file: 3,
                line: 1,
                column: 1
            }
        );
        assert_eq!(
            nodes[0].children[0].loc,
            Loc {
                file: 3,
                line: 2,
                column: 5
            }
        );
        assert_eq!(
            nodes[1].loc,
            Loc {
                file: 3,
                line: 4,
                column: 3
            }
        );
        assert_eq!(nodes[1].props[0].loc.column, 10);
    }

    #[test]
    fn syntax_errors_have_locations() {
        let errors = parse("sprite x=1\nsprite {", 0).unwrap_err();
        assert!(!errors.is_empty());
        assert!(errors[0].loc.line >= 2);
    }

    #[test]
    fn rejects_null_and_type_annotations() {
        assert!(parse("sprite x=#null", 0).is_err());
        assert!(parse("(ty)sprite", 0).is_err());
    }

    #[test]
    fn write_then_parse_round_trips() {
        let original = vec![
            Node::new("pskin").prop("version", 1).prop("screen", "play"),
            Node::new("sprite")
                .prop("show-when", "judge.last == pgreat")
                .prop("alpha", 0.5)
                .prop("on", true)
                .child(Node::new("key").prop("at-ms", 0).prop("x", -10))
                .child(Node::new("src").prop("image", "판정 \"문자\"")),
        ];
        let text = write(&original);
        let mut parsed = parse(&text, 0).unwrap();
        strip_locs(&mut parsed);
        assert_eq!(parsed, original);
    }
}
