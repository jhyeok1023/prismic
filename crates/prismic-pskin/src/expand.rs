//! 재사용 노드(`const`·`template`·`use`·`repeat`·`include`)를 펼친다(docs/skin-format.md 6절).

use std::collections::HashMap;

use crate::expr::{self, Scope, Slot};
use crate::names::{PropId, TimerId, Ty};
use crate::tree::{Diagnostic, Loc, Node, Value};

/// 펼치는 깊이(템플릿 안의 템플릿, 포함 안의 포함) 상한.
pub const MAX_DEPTH: usize = 16;
/// 펼친 노드 수 상한. 템플릿을 서로 겹쳐 무한히 커지는 문서를 막는다.
pub const MAX_NODES: usize = 100_000;

/// `include`가 가리키는 파일을 읽는다.
pub trait Includes {
    /// `path`(스킨 문서에 적힌 그대로)를 읽어 노드와 그 파일의 정규화한 경로를 돌려준다.
    /// `from`은 `include` 노드 위치이고, 상대 경로는 스킨 폴더 기준이다.
    fn load(&mut self, from: Loc, path: &str) -> Result<(Vec<Node>, String), Diagnostic>;
}

struct Template {
    params: Vec<String>,
    body: Vec<Node>,
}

struct Expander<'a> {
    includes: &'a mut dyn Includes,
    templates: HashMap<String, Template>,
    include_stack: Vec<String>,
    node_count: usize,
    errors: Vec<Diagnostic>,
}

/// 노드를 펼친다. 결과에는 재사용 노드가 남지 않는다. `root_path`는 순환 포함 검사용 정규화 경로다.
///
/// # Errors
///
/// 모르는 변수·템플릿, 인자 누락, 깊이·노드 수 상한, 순환 포함, 포함 파일을 읽지 못함.
pub fn expand(
    nodes: &[Node],
    root_path: &str,
    includes: &mut dyn Includes,
) -> Result<Vec<Node>, Vec<Diagnostic>> {
    let mut expander = Expander {
        includes,
        templates: HashMap::new(),
        include_stack: vec![root_path.to_owned()],
        node_count: 0,
        errors: Vec::new(),
    };
    let mut vars = Vec::new();
    let out = expander.expand_list(nodes, &mut vars, 0, true, true);
    if expander.errors.is_empty() {
        Ok(out)
    } else {
        Err(expander.errors)
    }
}

type Vars = Vec<(String, Value)>;

fn lookup<'v>(vars: &'v Vars, name: &str) -> Option<&'v Value> {
    vars.iter()
        .rev()
        .find(|(var, _)| var == name)
        .map(|(_, value)| value)
}

impl Expander<'_> {
    /// `top`이면 `template`을 정의할 수 있다. `keep_vars`면 이 목록의 `const`가 목록 뒤에서도 보인다.
    fn expand_list(
        &mut self,
        nodes: &[Node],
        vars: &mut Vars,
        depth: usize,
        top: bool,
        keep_vars: bool,
    ) -> Vec<Node> {
        let mut out = Vec::new();
        let scope_len = vars.len();
        for node in nodes {
            if self.node_count > MAX_NODES {
                break;
            }
            match node.name.as_str() {
                "const" => self.define_consts(node, vars),
                "template" => self.define_template(node, top),
                "use" => out.extend(self.expand_use(node, vars, depth)),
                "repeat" => out.extend(self.expand_repeat(node, vars, depth)),
                "include" => out.extend(self.expand_include(node, vars, depth, top)),
                _ => {
                    self.node_count += 1;
                    if self.node_count > MAX_NODES {
                        self.errors.push(Diagnostic::new(
                            node.loc,
                            format!("document expands to more than {MAX_NODES} nodes"),
                        ));
                        break;
                    }
                    out.push(self.substituted_node(node, vars, depth));
                }
            }
        }
        if !keep_vars {
            vars.truncate(scope_len);
        }
        out
    }

    fn substituted_node(&mut self, node: &Node, vars: &mut Vars, depth: usize) -> Node {
        let mut out = Node {
            name: node.name.clone(),
            args: Vec::with_capacity(node.args.len()),
            props: Vec::with_capacity(node.props.len()),
            children: Vec::new(),
            loc: node.loc,
        };
        for arg in &node.args {
            out.args.push(self.substitute(arg, vars, node.loc));
        }
        for prop in &node.props {
            let mut prop = prop.clone();
            prop.value = self.substitute(&prop.value, vars, prop.loc);
            out.props.push(prop);
        }
        out.children = self.expand_list(&node.children, vars, depth, false, false);
        out
    }

    fn substitute(&mut self, value: &Value, vars: &Vars, loc: Loc) -> Value {
        match substitute(value, vars) {
            Ok(value) => value,
            Err(message) => {
                self.errors.push(Diagnostic::new(loc, message));
                value.clone()
            }
        }
    }

    fn define_consts(&mut self, node: &Node, vars: &mut Vars) {
        if !node.args.is_empty() || !node.children.is_empty() {
            self.errors.push(Diagnostic::new(
                node.loc,
                "const takes only name=value pairs",
            ));
        }
        for prop in &node.props {
            let value = self.substitute(&prop.value, vars, prop.loc);
            vars.push((prop.name.clone(), value));
        }
    }

    fn define_template(&mut self, node: &Node, top: bool) {
        if !top {
            self.errors.push(Diagnostic::new(
                node.loc,
                "template can only be defined at the top level",
            ));
            return;
        }
        let mut args = node.args.iter();
        let Some(Value::Str(name)) = args.next() else {
            self.errors
                .push(Diagnostic::new(node.loc, "template needs a name"));
            return;
        };
        let mut params = Vec::new();
        for arg in args {
            match arg {
                Value::Str(param) => params.push(param.clone()),
                _ => self.errors.push(Diagnostic::new(
                    node.loc,
                    "template parameters must be names",
                )),
            }
        }
        if !node.props.is_empty() {
            self.errors.push(Diagnostic::new(
                node.loc,
                "template takes a name and parameter names only",
            ));
        }
        if self.templates.contains_key(name) {
            self.errors.push(Diagnostic::new(
                node.loc,
                format!("template '{name}' is already defined"),
            ));
            return;
        }
        self.templates.insert(
            name.clone(),
            Template {
                params,
                body: node.children.clone(),
            },
        );
    }

    fn too_deep(&mut self, node: &Node, depth: usize) -> bool {
        if depth >= MAX_DEPTH {
            self.errors.push(Diagnostic::new(
                node.loc,
                format!("nested deeper than {MAX_DEPTH} levels"),
            ));
            return true;
        }
        false
    }

    fn expand_use(&mut self, node: &Node, vars: &mut Vars, depth: usize) -> Vec<Node> {
        if self.too_deep(node, depth) {
            return Vec::new();
        }
        let Some(Value::Str(name)) = node.args.first() else {
            self.errors
                .push(Diagnostic::new(node.loc, "use needs a template name"));
            return Vec::new();
        };
        let Some(template) = self.templates.get(name) else {
            self.errors.push(Diagnostic::new(
                node.loc,
                format!("unknown template '{name}'"),
            ));
            return Vec::new();
        };
        let params = template.params.clone();
        let body = template.body.clone();
        let mut bound = Vec::with_capacity(params.len());
        for prop in &node.props {
            if !params.contains(&prop.name) {
                self.errors.push(Diagnostic::new(
                    prop.loc,
                    format!("template '{name}' has no parameter '{}'", prop.name),
                ));
                continue;
            }
            let value = self.substitute(&prop.value, vars, prop.loc);
            bound.push((prop.name.clone(), value));
        }
        for param in &params {
            if !bound.iter().any(|(bound_name, _)| bound_name == param) {
                self.errors.push(Diagnostic::new(
                    node.loc,
                    format!("template '{name}' needs parameter '{param}'"),
                ));
            }
        }
        let scope_len = vars.len();
        vars.extend(bound);
        let out = self.expand_list(&body, vars, depth + 1, false, false);
        vars.truncate(scope_len);
        out
    }

    fn expand_repeat(&mut self, node: &Node, vars: &mut Vars, depth: usize) -> Vec<Node> {
        if self.too_deep(node, depth) {
            return Vec::new();
        }
        let Some(Value::Str(var)) = node.args.first() else {
            self.errors
                .push(Diagnostic::new(node.loc, "repeat needs a variable name"));
            return Vec::new();
        };
        let items = match node
            .get("in")
            .map(|prop| self.substitute(&prop.value, vars, prop.loc))
        {
            Some(Value::Str(list)) => list
                .split_whitespace()
                .map(|item| match item.parse::<i64>() {
                    Ok(number) => Value::Int(number),
                    Err(_) => Value::Str(item.to_owned()),
                })
                .collect::<Vec<_>>(),
            Some(Value::Int(count)) => (0..count.max(0)).map(Value::Int).collect(),
            _ => {
                self.errors.push(Diagnostic::new(
                    node.loc,
                    "repeat needs in=\"a b c\" or in=<count>",
                ));
                return Vec::new();
            }
        };
        let index_var = match node.get("index") {
            Some(prop) => match &prop.value {
                Value::Str(name) => Some(name.clone()),
                _ => {
                    self.errors
                        .push(Diagnostic::new(prop.loc, "index must be a variable name"));
                    None
                }
            },
            None => None,
        };
        let mut out = Vec::new();
        for (index, item) in items.into_iter().enumerate() {
            let scope_len = vars.len();
            vars.push((var.clone(), item));
            if let Some(index_var) = &index_var {
                vars.push((index_var.clone(), Value::Int(index as i64)));
            }
            out.extend(self.expand_list(&node.children, vars, depth + 1, false, false));
            vars.truncate(scope_len);
            if self.node_count > MAX_NODES {
                break;
            }
        }
        out
    }

    fn expand_include(
        &mut self,
        node: &Node,
        vars: &mut Vars,
        depth: usize,
        top: bool,
    ) -> Vec<Node> {
        if self.too_deep(node, depth) {
            return Vec::new();
        }
        let Some(Value::Str(path)) = node.args.first() else {
            self.errors
                .push(Diagnostic::new(node.loc, "include needs a path"));
            return Vec::new();
        };
        let (nodes, canonical) = match self.includes.load(node.loc, path) {
            Ok(loaded) => loaded,
            Err(error) => {
                self.errors.push(error);
                return Vec::new();
            }
        };
        if self.include_stack.contains(&canonical) {
            self.errors.push(Diagnostic::new(
                node.loc,
                format!("include cycle at '{path}'"),
            ));
            return Vec::new();
        }
        if let Some(header) = nodes.iter().find(|included| included.name == "pskin") {
            self.errors.push(Diagnostic::new(
                header.loc,
                "an included file cannot have a pskin node",
            ));
        }
        self.include_stack.push(canonical);
        // 포함한 파일의 `const`는 포함한 자리 뒤에서도 보인다(그 자리에 노드를 쓴 것과 같다).
        let out = self.expand_list(&nodes, vars, depth + 1, top, true);
        self.include_stack.pop();
        out
    }
}

/// 문자열 값의 `{이름}`과 `$이름`을 변수 값으로 바꾼다. `$`가 있었으면 결과를 상수 식으로 계산해 본다.
fn substitute(value: &Value, vars: &Vars) -> Result<Value, String> {
    let Value::Str(text) = value else {
        return Ok(value.clone());
    };
    if !text.contains('{') && !text.contains('$') {
        return Ok(value.clone());
    }
    let braced = substitute_braces(text, vars);
    if !braced.contains('$') {
        return Ok(Value::Str(braced));
    }
    let mut out = String::with_capacity(braced.len());
    let mut chars = braced.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '$' {
            out.push(ch);
            continue;
        }
        let mut name = String::new();
        while let Some(&next) = chars.peek() {
            if next.is_ascii_alphanumeric() || next == '_' || next == '-' {
                name.push(next);
                chars.next();
            } else {
                break;
            }
        }
        let var = lookup(vars, &name).ok_or_else(|| format!("unknown variable '${name}'"))?;
        out.push_str(&var.to_text());
    }
    Ok(constant_value(&out).unwrap_or(Value::Str(out)))
}

fn substitute_braces(text: &str, vars: &Vars) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) if lookup(vars, &after[..close]).is_some() => {
                if let Some(var) = lookup(vars, &after[..close]) {
                    out.push_str(&var.to_text());
                }
                rest = &after[close + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// 게임 값 없이 계산되는 식이면 그 값.
fn constant_value(text: &str) -> Option<Value> {
    struct Empty;
    impl Scope for Empty {
        fn prop(&self, _name: &str) -> Option<(PropId, Ty)> {
            None
        }
        fn timer(&self, _name: &str) -> Option<TimerId> {
            None
        }
        fn option(&self, _title: &str) -> Option<String> {
            None
        }
    }
    match expr::compile(text, &Empty).ok()?.constant()? {
        Slot::Int(number) => Some(Value::Int(i64::from(number))),
        Slot::Float(number) => Some(Value::Float(f64::from(number))),
        Slot::Bool(flag) => Some(Value::Bool(flag)),
        Slot::None | Slot::Enum(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax;

    struct MapIncludes(Vec<(&'static str, &'static str)>);

    impl Includes for MapIncludes {
        fn load(&mut self, from: Loc, path: &str) -> Result<(Vec<Node>, String), Diagnostic> {
            let (_, text) = self
                .0
                .iter()
                .find(|(name, _)| *name == path)
                .ok_or_else(|| Diagnostic::new(from, "missing"))?;
            let nodes = syntax::parse(text, 1).map_err(|mut errors| errors.remove(0))?;
            Ok((nodes, path.to_owned()))
        }
    }

    fn run(text: &str) -> Result<Vec<Node>, Vec<Diagnostic>> {
        let nodes = syntax::parse(text, 0).unwrap();
        expand(&nodes, "root", &mut MapIncludes(Vec::new()))
    }

    fn prop<'a>(node: &'a Node, name: &str) -> &'a Value {
        &node.get(name).unwrap().value
    }

    #[test]
    fn templates_and_repeat_expand() {
        let nodes = run(r#"
            const lane-w=60
            template "beam" lane x {
                sprite timer="key.on.{lane}" x="$x" w="$lane-w"
            }
            repeat lane in="scratch 1 2" index=i {
                use "beam" lane="$lane" x="100 + $i * 62"
            }
        "#)
        .unwrap();
        assert_eq!(nodes.len(), 3);
        assert_eq!(
            prop(&nodes[0], "timer"),
            &Value::Str("key.on.scratch".into())
        );
        assert_eq!(prop(&nodes[0], "x"), &Value::Int(100));
        assert_eq!(prop(&nodes[2], "timer"), &Value::Str("key.on.2".into()));
        assert_eq!(prop(&nodes[2], "x"), &Value::Int(224));
        assert_eq!(prop(&nodes[2], "w"), &Value::Int(60));
    }

    #[test]
    fn runtime_expressions_stay_strings() {
        let nodes = run(r#"
            const limit=1000
            sprite show-when="score.ex > $limit" text="{unknown} stays"
        "#)
        .unwrap();
        assert_eq!(
            prop(&nodes[0], "show-when"),
            &Value::Str("score.ex > 1000".into())
        );
        assert_eq!(
            prop(&nodes[0], "text"),
            &Value::Str("{unknown} stays".into())
        );
    }

    #[test]
    fn consts_are_scoped_to_their_block() {
        let errors = run(r#"
            draw {
                const inner=1
            }
            sprite x="$inner"
        "#)
        .unwrap_err();
        assert!(errors[0].message.contains("$inner"));
    }

    #[test]
    fn reports_template_mistakes() {
        let errors = run(r#"
            template "t" a { sprite }
            use "t"
            use "t" a=1 b=2
            use "missing"
        "#)
        .unwrap_err();
        assert_eq!(errors.len(), 3);
    }

    #[test]
    fn recursive_templates_stop_at_the_depth_limit() {
        let errors = run(r#"
            template "loop" { use "loop" }
            use "loop"
        "#)
        .unwrap_err();
        assert!(errors[0].message.contains("deeper"));
    }

    #[test]
    fn exponential_templates_stop_at_the_node_limit() {
        let mut text = String::from("template \"t0\" { sprite }\n");
        for level in 1..14 {
            let prev = level - 1;
            text.push_str(&format!(
                "template \"t{level}\" {{ use \"t{prev}\"; use \"t{prev}\"; use \"t{prev}\"; use \"t{prev}\" }}\n"
            ));
        }
        text.push_str("use \"t13\"\n");
        let errors = run(&text).unwrap_err();
        assert!(errors.iter().any(|error| error.message.contains("nodes")));
    }

    #[test]
    fn includes_splice_and_detect_cycles() {
        let nodes = syntax::parse("include \"a.pskin\"\nsprite x=\"$from-a\"", 0).unwrap();
        let mut includes = MapIncludes(vec![(
            "a.pskin",
            "const from-a=7\nimage \"x\" path=\"x.png\"",
        )]);
        let out = expand(&nodes, "root", &mut includes).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(prop(&out[1], "x"), &Value::Int(7));

        let mut cyclic = MapIncludes(vec![("a.pskin", "include \"a.pskin\"")]);
        let errors = expand(&nodes, "root", &mut cyclic).unwrap_err();
        assert!(errors[0].message.contains("cycle"));
    }
}
