use std::fmt;
use std::path::PathBuf;

/// 스킨 문서 안의 위치. `file`은 `SourceFiles` 인덱스이고, `line`·`column`은 1부터 센다.
/// 가져오기가 만든 노드처럼 파일이 없으면 `line`이 0이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Loc {
    pub file: u32,
    pub line: u32,
    pub column: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
}

impl Value {
    /// 숫자면 `f64`로.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(value) => Some(*value as f64),
            Self::Float(value) => Some(*value),
            Self::Bool(_) | Self::Str(_) => None,
        }
    }

    /// 템플릿 치환과 이름 비교에 쓰는 글자 표현. 정수와 문자열은 그대로다.
    pub fn to_text(&self) -> String {
        match self {
            Self::Int(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Bool(value) => value.to_string(),
            Self::Str(value) => value.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prop {
    pub name: String,
    pub value: Value,
    pub loc: Loc,
}

/// 스킨 문서의 노드. KDL 노드와 같은 모양이고 형식(LR2·Lua·`.pskin`)과 상관없이 같다.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    pub name: String,
    pub args: Vec<Value>,
    pub props: Vec<Prop>,
    pub children: Vec<Node>,
    pub loc: Loc,
}

impl Node {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    pub fn arg(mut self, value: impl Into<Value>) -> Self {
        self.args.push(value.into());
        self
    }

    pub fn prop(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        self.props.push(Prop {
            name: name.into(),
            value: value.into(),
            loc: self.loc,
        });
        self
    }

    pub fn child(mut self, node: Node) -> Self {
        self.children.push(node);
        self
    }

    /// 같은 이름의 속성이 여럿이면 마지막 것이다(KDL 규칙).
    pub fn get(&self, name: &str) -> Option<&Prop> {
        self.props.iter().rev().find(|prop| prop.name == name)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Str(value.to_owned())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Str(value)
    }
}

/// 문서를 이룬 파일들. `Loc::file`이 가리킨다.
#[derive(Debug, Clone, Default)]
pub struct SourceFiles {
    pub paths: Vec<PathBuf>,
}

impl SourceFiles {
    pub fn add(&mut self, path: PathBuf) -> u32 {
        self.paths.push(path);
        u32::try_from(self.paths.len() - 1).unwrap_or(u32::MAX)
    }
}

/// 스킨 문서의 오류 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub loc: Loc,
    pub message: String,
}

impl Diagnostic {
    pub fn new(loc: Loc, message: impl Into<String>) -> Self {
        Self {
            loc,
            message: message.into(),
        }
    }
}

/// 읽기·펼치기·컴파일에서 모은 오류들. 비어 있지 않다.
#[derive(Debug, Clone)]
pub struct Diagnostics {
    pub files: SourceFiles,
    pub items: Vec<Diagnostic>,
}

impl fmt::Display for Diagnostics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, item) in self.items.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            let path = self
                .files
                .paths
                .get(item.loc.file as usize)
                .map_or_else(|| "<generated>".into(), |path| path.display().to_string());
            if item.loc.line == 0 {
                write!(f, "{path}: {}", item.message)?;
            } else {
                write!(
                    f,
                    "{path}:{}:{}: {}",
                    item.loc.line, item.loc.column, item.message
                )?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for Diagnostics {}
