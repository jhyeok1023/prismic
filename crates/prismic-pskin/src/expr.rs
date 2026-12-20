//! 식 언어(docs/skin-format.md 8절). 문자열 식을 형 검사하고 상수를 접은 뒤 스택 바이트코드로 바꾼다.
//! `eval`은 고정 크기 스택으로 돌고 할당하지 않는다. 잘못된 바이트코드(캐시가 망가진 경우)도 패닉하지 않고
//! `Slot::None`을 돌려준다.

use crate::names::{EnumKind, PropId, TimerId, Ty};

/// 식 하나의 최대 스택 깊이.
pub const MAX_STACK: usize = 16;
/// 식 하나의 최대 명령 수.
pub const MAX_OPS: usize = 256;

/// 실행 중 값. `None`은 "지금 정할 수 없는 값"이다(8.3절).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slot {
    None,
    Bool(bool),
    Int(i32),
    Float(f32),
    Enum(u8),
}

impl Slot {
    /// `Bool(true)`만 참이다. 없음은 거짓이다.
    pub fn is_true(self) -> bool {
        matches!(self, Self::Bool(true))
    }

    pub fn as_f32(self) -> Option<f32> {
        match self {
            Self::Int(value) => Some(value as f32),
            Self::Float(value) => Some(value),
            Self::None | Self::Bool(_) | Self::Enum(_) => None,
        }
    }

    /// 소수는 0 쪽으로 자른다(범위 밖은 포화).
    pub fn as_i32(self) -> Option<i32> {
        match self {
            Self::Int(value) => Some(value),
            Self::Float(value) => Some(value as i32),
            Self::Enum(value) => Some(i32::from(value)),
            Self::None | Self::Bool(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Const(Slot),
    Load(PropId),
    TimerOn(TimerId),
    Not,
    Neg,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    /// 맨 위 값을 bool로(없음은 거짓).
    ToBool,
    /// 맨 위가 참이 아니면 `false`로 바꾸고 건너뛴다. 참이면 꺼낸다(`&&`).
    AndJump(u16),
    /// 맨 위가 참이면 `true`로 바꾸고 건너뛴다. 아니면 꺼낸다(`||`).
    OrJump(u16),
    /// 꺼내서 참이 아니면 건너뛴다.
    JumpIfFalse(u16),
    Jump(u16),
    Min,
    Max,
    Abs,
    Clamp,
    Floor,
    Ceil,
    Round,
    ToInt,
    ToFloat,
    Has,
}

/// 식이 읽는 게임 값. 앱이 화면마다 구현한다.
pub trait Values {
    /// `id`의 지금 값. 형은 `names::PROPS`의 형과 맞아야 하고, 모르면 `Slot::None`.
    fn value(&self, id: PropId) -> Slot;
    fn timer_on(&self, id: TimerId) -> bool;
}

/// 게임 값이 없는 상수 계산용.
pub struct NoValues;

impl Values for NoValues {
    fn value(&self, _id: PropId) -> Slot {
        Slot::None
    }

    fn timer_on(&self, _id: TimerId) -> bool {
        false
    }
}

/// 바이트코드를 돌린다. 스택이 넘치거나 모자라거나 점프가 범위 밖이면 `Slot::None`.
pub fn eval(ops: &[Op], values: &dyn Values) -> Slot {
    let mut stack = [Slot::None; MAX_STACK];
    let mut len = 0usize;
    let mut pc = 0usize;
    macro_rules! pop {
        () => {{
            if len == 0 {
                return Slot::None;
            }
            len -= 1;
            stack[len]
        }};
    }
    macro_rules! push {
        ($value:expr) => {{
            if len == MAX_STACK {
                return Slot::None;
            }
            stack[len] = $value;
            len += 1;
        }};
    }
    while let Some(&op) = ops.get(pc) {
        pc += 1;
        match op {
            Op::Const(value) => push!(value),
            Op::Load(id) => push!(values.value(id)),
            Op::TimerOn(id) => push!(Slot::Bool(values.timer_on(id))),
            Op::Not => {
                let value = pop!();
                push!(match value {
                    Slot::Bool(flag) => Slot::Bool(!flag),
                    _ => Slot::None,
                });
            }
            Op::Neg => {
                let value = pop!();
                push!(match value {
                    Slot::Int(number) => Slot::Int(number.wrapping_neg()),
                    Slot::Float(number) => Slot::Float(-number),
                    _ => Slot::None,
                });
            }
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem | Op::Min | Op::Max => {
                let right = pop!();
                let left = pop!();
                push!(arith(op, left, right));
            }
            Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::Eq | Op::Ne => {
                let right = pop!();
                let left = pop!();
                push!(Slot::Bool(compare(op, left, right)));
            }
            Op::ToBool => {
                let value = pop!();
                push!(Slot::Bool(value.is_true()));
            }
            Op::AndJump(offset) => {
                let value = pop!();
                if value.is_true() {
                    continue;
                }
                push!(Slot::Bool(false));
                pc += usize::from(offset);
            }
            Op::OrJump(offset) => {
                let value = pop!();
                if !value.is_true() {
                    continue;
                }
                push!(Slot::Bool(true));
                pc += usize::from(offset);
            }
            Op::JumpIfFalse(offset) => {
                if !pop!().is_true() {
                    pc += usize::from(offset);
                }
            }
            Op::Jump(offset) => pc += usize::from(offset),
            Op::Abs => {
                let value = pop!();
                push!(match value {
                    Slot::Int(number) => Slot::Int(number.wrapping_abs()),
                    Slot::Float(number) => Slot::Float(number.abs()),
                    _ => Slot::None,
                });
            }
            Op::Clamp => {
                let high = pop!();
                let low = pop!();
                let value = pop!();
                push!(arith(Op::Min, arith(Op::Max, value, low), high));
            }
            Op::Floor | Op::Ceil | Op::Round | Op::ToInt => {
                let value = pop!();
                push!(match value {
                    Slot::Int(number) => Slot::Int(number),
                    Slot::Float(number) => Slot::Int(match op {
                        Op::Floor => number.floor(),
                        Op::Ceil => number.ceil(),
                        Op::Round => number.round(),
                        _ => number.trunc(),
                    } as i32),
                    _ => Slot::None,
                });
            }
            Op::ToFloat => {
                let value = pop!();
                push!(value.as_f32().map_or(Slot::None, Slot::Float));
            }
            Op::Has => {
                let value = pop!();
                push!(Slot::Bool(value != Slot::None));
            }
        }
    }
    if len == 1 { stack[0] } else { Slot::None }
}

fn arith(op: Op, left: Slot, right: Slot) -> Slot {
    match (left, right) {
        (Slot::Int(a), Slot::Int(b)) => Slot::Int(match op {
            Op::Add => a.wrapping_add(b),
            Op::Sub => a.wrapping_sub(b),
            Op::Mul => a.wrapping_mul(b),
            // 그리는 도중에 패닉하지 않도록 0으로 나누면 0이다(8.2절).
            Op::Div if b == 0 => 0,
            Op::Div => a.wrapping_div(b),
            Op::Rem if b == 0 => 0,
            Op::Rem => a.wrapping_rem(b),
            Op::Min => a.min(b),
            _ => a.max(b),
        }),
        _ => match (left.as_f32(), right.as_f32()) {
            (Some(a), Some(b)) => Slot::Float(match op {
                Op::Add => a + b,
                Op::Sub => a - b,
                Op::Mul => a * b,
                Op::Div if b == 0.0 => 0.0,
                Op::Div => a / b,
                Op::Rem if b == 0.0 => 0.0,
                Op::Rem => a % b,
                Op::Min => a.min(b),
                _ => a.max(b),
            }),
            _ => Slot::None,
        },
    }
}

fn compare(op: Op, left: Slot, right: Slot) -> bool {
    match (left, right) {
        (Slot::None, _) | (_, Slot::None) => false,
        (Slot::Bool(a), Slot::Bool(b)) => match op {
            Op::Eq => a == b,
            Op::Ne => a != b,
            _ => false,
        },
        (Slot::Enum(a), Slot::Enum(b)) => match op {
            Op::Eq => a == b,
            Op::Ne => a != b,
            _ => false,
        },
        (Slot::Int(a), Slot::Int(b)) => match op {
            Op::Lt => a < b,
            Op::Le => a <= b,
            Op::Gt => a > b,
            Op::Ge => a >= b,
            Op::Eq => a == b,
            _ => a != b,
        },
        _ => match (left.as_f32(), right.as_f32()) {
            (Some(a), Some(b)) => match op {
                Op::Lt => a < b,
                Op::Le => a <= b,
                Op::Gt => a > b,
                Op::Ge => a >= b,
                Op::Eq => a == b,
                _ => a != b,
            },
            _ => false,
        },
    }
}

/// 바이트코드가 스택 범위와 점프 범위를 지키는지 본다. 캐시에서 읽은 식을 쓰기 전에 부른다.
pub fn validate(ops: &[Op]) -> bool {
    if ops.is_empty() || ops.len() > MAX_OPS {
        return false;
    }
    // 점프는 앞으로만 가므로 위치마다 들어오는 깊이를 한 번에 계산할 수 있다.
    let mut depth_at: [Option<usize>; MAX_OPS + 1] = [None; MAX_OPS + 1];
    depth_at[0] = Some(0);
    for (pc, op) in ops.iter().enumerate() {
        let Some(depth) = depth_at[pc] else {
            continue;
        };
        let (pops, pushes) = stack_effect(*op);
        if depth < pops || depth - pops + pushes > MAX_STACK {
            return false;
        }
        let after = depth - pops + pushes;
        let mut flow = |target: usize, depth: usize| -> bool {
            if target > ops.len() {
                return false;
            }
            match depth_at[target] {
                Some(existing) => existing == depth,
                None => {
                    depth_at[target] = Some(depth);
                    true
                }
            }
        };
        let next = pc + 1;
        let ok = match *op {
            // 건너뛸 때는 값 하나를 남기고, 이어갈 때는 꺼낸다.
            Op::AndJump(offset) | Op::OrJump(offset) => {
                flow(next + usize::from(offset), depth) && flow(next, depth - 1)
            }
            Op::JumpIfFalse(offset) => flow(next + usize::from(offset), after) && flow(next, after),
            Op::Jump(offset) => flow(next + usize::from(offset), after),
            _ => flow(next, after),
        };
        if !ok {
            return false;
        }
    }
    depth_at[ops.len()] == Some(1)
}

fn stack_effect(op: Op) -> (usize, usize) {
    match op {
        Op::Const(_) | Op::Load(_) | Op::TimerOn(_) => (0, 1),
        Op::Not | Op::Neg | Op::ToBool | Op::Abs | Op::Floor | Op::Ceil | Op::Round => (1, 1),
        Op::ToInt | Op::ToFloat | Op::Has => (1, 1),
        Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem | Op::Min | Op::Max => (2, 1),
        Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::Eq | Op::Ne => (2, 1),
        Op::Clamp => (3, 1),
        Op::AndJump(_) | Op::OrJump(_) => (1, 1),
        Op::JumpIfFalse(_) => (1, 0),
        Op::Jump(_) => (0, 0),
    }
}

/// 식이 이름을 찾는 곳.
pub trait Scope {
    fn prop(&self, name: &str) -> Option<(PropId, Ty)>;
    fn timer(&self, name: &str) -> Option<TimerId>;
    /// 옵션 제목 → 고른 라벨.
    fn option(&self, title: &str) -> Option<String>;
}

/// 컴파일한 식.
#[derive(Debug, Clone, PartialEq)]
pub struct Compiled {
    pub ops: Vec<Op>,
    pub ty: Ty,
}

impl Compiled {
    /// 상수로 접혔으면 그 값.
    pub fn constant(&self) -> Option<Slot> {
        match self.ops.as_slice() {
            [Op::Const(value)] => Some(*value),
            _ => None,
        }
    }
}

/// 식을 컴파일한다.
///
/// # Errors
///
/// 문법 오류, 모르는 이름, 형 오류, 스택·명령 수 상한 초과. 메시지에 식 안의 글자 위치가 들어간다.
pub fn compile(source: &str, scope: &dyn Scope) -> Result<Compiled, String> {
    let tokens = lex(source)?;
    let mut parser = Parser { tokens, pos: 0 };
    let ast = parser.expr(0)?;
    if let Some(token) = parser.tokens.get(parser.pos) {
        return Err(format!("unexpected token at column {}", token.at + 1));
    }
    let typed = check(&ast, scope)?;
    if typed.ty == Ty::Str {
        return Err("a string can only be compared with ==".into());
    }
    let mut ops = Vec::new();
    emit(&typed, &mut ops)?;
    if ops.len() > MAX_OPS {
        return Err(format!("expression is longer than {MAX_OPS} instructions"));
    }
    if !validate(&ops) {
        return Err(format!(
            "expression needs more than {MAX_STACK} stack slots"
        ));
    }
    Ok(Compiled { ops, ty: typed.ty })
}

#[derive(Debug, Clone, PartialEq)]
enum TokenKind {
    Int(i64),
    Float(f64),
    Name(String),
    Str(String),
    Punct(&'static str),
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    at: usize,
}

const PUNCTS: [&str; 20] = [
    "&&", "||", "==", "!=", "<=", ">=", "<", ">", "+", "-", "*", "/", "%", "!", "(", ")", ",", "?",
    ":", "=",
];

fn lex(source: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        let at = i;
        if ch.is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            let kind = if text.contains('.') {
                TokenKind::Float(
                    text.parse()
                        .map_err(|_| format!("bad number at column {}", at + 1))?,
                )
            } else {
                TokenKind::Int(
                    text.parse()
                        .map_err(|_| format!("bad number at column {}", at + 1))?,
                )
            };
            tokens.push(Token { kind, at });
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let start = i;
            i += 1;
            // 이름 안의 `-`는 뒤에 글자가 올 때만 이름의 일부다(`empty-poor`). 빼기는 띄어 쓴다.
            while i < chars.len() {
                let c = chars[i];
                let next = chars.get(i + 1).copied();
                let part = c.is_ascii_alphanumeric()
                    || c == '_'
                    || (c == '-' && next.is_some_and(|n| n.is_ascii_alphabetic()))
                    || (c == '.' && next.is_some_and(|n| n.is_ascii_alphanumeric()));
                if !part {
                    break;
                }
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::Name(chars[start..i].iter().collect()),
                at,
            });
            continue;
        }
        if ch == '"' {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != '"' {
                i += 1;
            }
            if i == chars.len() {
                return Err(format!("unterminated string at column {}", at + 1));
            }
            tokens.push(Token {
                kind: TokenKind::Str(chars[start..i].iter().collect()),
                at,
            });
            i += 1;
            continue;
        }
        let rest: String = chars[i..chars.len().min(i + 2)].iter().collect();
        let Some(punct) = PUNCTS.iter().find(|punct| rest.starts_with(**punct)) else {
            return Err(format!("unexpected character '{ch}' at column {}", at + 1));
        };
        if *punct == "=" {
            return Err(format!("use == to compare (column {})", at + 1));
        }
        i += punct.chars().count();
        tokens.push(Token {
            kind: TokenKind::Punct(punct),
            at,
        });
    }
    Ok(tokens)
}

#[derive(Debug, Clone)]
enum Ast {
    Int(i64, usize),
    Float(f64),
    Str(String),
    Name(String, usize),
    Unary(&'static str, Box<Ast>, usize),
    Binary(&'static str, Box<Ast>, Box<Ast>, usize),
    Ternary(Box<Ast>, Box<Ast>, Box<Ast>, usize),
    Call(String, Vec<Ast>, usize),
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

fn binary_power(punct: &str) -> Option<u8> {
    Some(match punct {
        "||" => 1,
        "&&" => 2,
        "==" | "!=" => 3,
        "<" | "<=" | ">" | ">=" => 4,
        "+" | "-" => 5,
        "*" | "/" | "%" => 6,
        _ => return None,
    })
}

impl Parser {
    fn peek_punct(&self) -> Option<&'static str> {
        match self.tokens.get(self.pos) {
            Some(Token {
                kind: TokenKind::Punct(punct),
                ..
            }) => Some(punct),
            _ => None,
        }
    }

    fn at(&self) -> usize {
        self.tokens
            .get(self.pos)
            .or(self.tokens.last())
            .map_or(0, |token| token.at)
    }

    fn expect(&mut self, punct: &str) -> Result<(), String> {
        if self.peek_punct() == Some(punct) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected '{punct}' at column {}", self.at() + 1))
        }
    }

    fn expr(&mut self, min_power: u8) -> Result<Ast, String> {
        let mut left = self.unary()?;
        loop {
            let at = self.at();
            match self.peek_punct() {
                Some("?") if min_power == 0 => {
                    self.pos += 1;
                    let then = self.expr(0)?;
                    self.expect(":")?;
                    let otherwise = self.expr(0)?;
                    left = Ast::Ternary(Box::new(left), Box::new(then), Box::new(otherwise), at);
                }
                Some(punct) => {
                    let Some(power) = binary_power(punct) else {
                        break;
                    };
                    if power <= min_power {
                        break;
                    }
                    self.pos += 1;
                    let right = self.expr(power)?;
                    left = Ast::Binary(punct, Box::new(left), Box::new(right), at);
                }
                None => break,
            }
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Ast, String> {
        let at = self.at();
        match self.peek_punct() {
            Some(punct @ ("!" | "-")) => {
                self.pos += 1;
                Ok(Ast::Unary(punct, Box::new(self.unary()?), at))
            }
            _ => self.primary(),
        }
    }

    fn primary(&mut self) -> Result<Ast, String> {
        let Some(token) = self.tokens.get(self.pos).cloned() else {
            return Err("expression ended early".into());
        };
        self.pos += 1;
        match token.kind {
            TokenKind::Int(value) => Ok(Ast::Int(value, token.at)),
            TokenKind::Float(value) => Ok(Ast::Float(value)),
            TokenKind::Str(value) => Ok(Ast::Str(value)),
            TokenKind::Name(name) => {
                if self.peek_punct() == Some("(") {
                    self.pos += 1;
                    let mut args = Vec::new();
                    if self.peek_punct() != Some(")") {
                        loop {
                            args.push(self.expr(0)?);
                            if self.peek_punct() == Some(",") {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(")")?;
                    Ok(Ast::Call(name, args, token.at))
                } else {
                    Ok(Ast::Name(name, token.at))
                }
            }
            TokenKind::Punct("(") => {
                let inner = self.expr(0)?;
                self.expect(")")?;
                Ok(inner)
            }
            TokenKind::Punct(_) => Err(format!("unexpected token at column {}", token.at + 1)),
        }
    }
}

/// 형 검사를 마친 식. `Const`는 상수로 접힌 값이다.
#[derive(Debug, Clone)]
struct Typed {
    ty: Ty,
    node: TypedNode,
}

#[derive(Debug, Clone)]
enum TypedNode {
    Const(Slot),
    ConstStr(String),
    Load(PropId),
    TimerOn(TimerId),
    Apply(Op, Vec<Typed>),
    And(Box<Typed>, Box<Typed>),
    Or(Box<Typed>, Box<Typed>),
    Ternary(Box<Typed>, Box<Typed>, Box<Typed>),
}

fn is_numeric(ty: Ty) -> bool {
    matches!(ty, Ty::Int | Ty::Float)
}

fn numeric_join(a: Ty, b: Ty) -> Ty {
    if a == Ty::Int && b == Ty::Int {
        Ty::Int
    } else {
        Ty::Float
    }
}

fn constant(ty: Ty, value: Slot) -> Typed {
    Typed {
        ty,
        node: TypedNode::Const(value),
    }
}

/// 자식이 모두 상수면 계산해서 상수로 바꾼다.
fn folded(typed: Typed) -> Result<Typed, String> {
    let all_const = match &typed.node {
        TypedNode::Apply(_, args) => args
            .iter()
            .all(|arg| matches!(arg.node, TypedNode::Const(_))),
        _ => false,
    };
    if !all_const {
        return Ok(typed);
    }
    let mut ops = Vec::new();
    emit(&typed, &mut ops)?;
    Ok(constant(typed.ty, eval(&ops, &NoValues)))
}

/// 정수 식을 소수 자리에 쓸 때 바꾼다.
fn coerced(typed: Typed, ty: Ty) -> Result<Typed, String> {
    if typed.ty == Ty::Int && ty == Ty::Float {
        folded(Typed {
            ty,
            node: TypedNode::Apply(Op::ToFloat, vec![typed]),
        })
    } else {
        Ok(typed)
    }
}

fn check(ast: &Ast, scope: &dyn Scope) -> Result<Typed, String> {
    match ast {
        Ast::Int(value, at) => i32::try_from(*value)
            .map(|value| constant(Ty::Int, Slot::Int(value)))
            .map_err(|_| format!("integer out of range at column {}", at + 1)),
        Ast::Float(value) => Ok(constant(Ty::Float, Slot::Float(*value as f32))),
        Ast::Str(value) => Ok(Typed {
            ty: Ty::Str,
            node: TypedNode::ConstStr(value.clone()),
        }),
        Ast::Name(name, at) => check_name(name, *at, scope),
        Ast::Unary(punct, inner, at) => {
            let inner = check(inner, scope)?;
            let (op, ty) = match (*punct, inner.ty) {
                ("!", Ty::Bool) => (Op::Not, Ty::Bool),
                ("-", ty) if is_numeric(ty) => (Op::Neg, ty),
                _ => return Err(format!("'{punct}' does not apply here (column {})", at + 1)),
            };
            folded(Typed {
                ty,
                node: TypedNode::Apply(op, vec![inner]),
            })
        }
        Ast::Binary(punct, left, right, at) => check_binary(punct, left, right, *at, scope),
        Ast::Ternary(cond, then, otherwise, at) => {
            let cond = check(cond, scope)?;
            let then = check(then, scope)?;
            let otherwise = check(otherwise, scope)?;
            if cond.ty != Ty::Bool {
                return Err(format!("condition must be bool (column {})", at + 1));
            }
            let ty = if then.ty == otherwise.ty && then.ty != Ty::Str {
                then.ty
            } else if is_numeric(then.ty) && is_numeric(otherwise.ty) {
                Ty::Float
            } else {
                return Err(format!("branches have different types (column {})", at + 1));
            };
            Ok(match cond.node {
                TypedNode::Const(value) if value.is_true() => coerced(then, ty)?,
                TypedNode::Const(_) => coerced(otherwise, ty)?,
                _ => Typed {
                    ty,
                    node: TypedNode::Ternary(Box::new(cond), Box::new(then), Box::new(otherwise)),
                },
            })
        }
        Ast::Call(name, args, at) => check_call(name, args, *at, scope),
    }
}

fn check_name(name: &str, at: usize, scope: &dyn Scope) -> Result<Typed, String> {
    match name {
        "true" => return Ok(constant(Ty::Bool, Slot::Bool(true))),
        "false" => return Ok(constant(Ty::Bool, Slot::Bool(false))),
        _ => {}
    }
    match scope.prop(name) {
        Some((_, Ty::Str)) => Err(format!(
            "'{name}' is a string; only text parts can show it (column {})",
            at + 1
        )),
        Some((id, ty)) => Ok(Typed {
            ty,
            node: TypedNode::Load(id),
        }),
        None => Err(format!("unknown name '{name}' (column {})", at + 1)),
    }
}

fn enum_literal(ast: &Ast, kind: EnumKind) -> Option<Typed> {
    let Ast::Name(name, _) = ast else {
        return None;
    };
    kind.variant(name)
        .map(|index| constant(Ty::Enum(kind), Slot::Enum(index)))
}

fn check_binary(
    punct: &'static str,
    left_ast: &Ast,
    right_ast: &Ast,
    at: usize,
    scope: &dyn Scope,
) -> Result<Typed, String> {
    let (left, right) = if matches!(punct, "==" | "!=") {
        // 열거형 값 이름(`pgreat`)은 다른 쪽 피연산자의 형으로 찾는다.
        match (check(left_ast, scope), check(right_ast, scope)) {
            (Ok(left), Ok(right)) => (left, right),
            (Ok(left), Err(error)) => match left.ty {
                Ty::Enum(kind) => (left, enum_literal(right_ast, kind).ok_or(error)?),
                _ => return Err(error),
            },
            (Err(error), Ok(right)) => match right.ty {
                Ty::Enum(kind) => (enum_literal(left_ast, kind).ok_or(error)?, right),
                _ => return Err(error),
            },
            (Err(error), Err(_)) => return Err(error),
        }
    } else {
        (check(left_ast, scope)?, check(right_ast, scope)?)
    };
    let mismatch = || {
        format!(
            "'{punct}' does not apply to these types (column {})",
            at + 1
        )
    };
    match punct {
        "&&" | "||" => {
            if left.ty != Ty::Bool || right.ty != Ty::Bool {
                return Err(mismatch());
            }
            let is_and = punct == "&&";
            Ok(match (&left.node, &right.node) {
                (TypedNode::Const(value), _) if value.is_true() == is_and => right,
                (TypedNode::Const(_), _) => left,
                _ => Typed {
                    ty: Ty::Bool,
                    node: if is_and {
                        TypedNode::And(Box::new(left), Box::new(right))
                    } else {
                        TypedNode::Or(Box::new(left), Box::new(right))
                    },
                },
            })
        }
        "==" | "!=" => {
            if let (TypedNode::ConstStr(a), TypedNode::ConstStr(b)) = (&left.node, &right.node) {
                let equal = a == b;
                return Ok(constant(Ty::Bool, Slot::Bool(equal == (punct == "=="))));
            }
            let comparable = (left.ty == right.ty && left.ty != Ty::Str)
                || (is_numeric(left.ty) && is_numeric(right.ty));
            if !comparable {
                return Err(mismatch());
            }
            let op = if punct == "==" { Op::Eq } else { Op::Ne };
            folded(Typed {
                ty: Ty::Bool,
                node: TypedNode::Apply(op, vec![left, right]),
            })
        }
        _ => {
            if !is_numeric(left.ty) || !is_numeric(right.ty) {
                return Err(mismatch());
            }
            let (op, ty) = match punct {
                "<" => (Op::Lt, Ty::Bool),
                "<=" => (Op::Le, Ty::Bool),
                ">" => (Op::Gt, Ty::Bool),
                ">=" => (Op::Ge, Ty::Bool),
                "+" => (Op::Add, numeric_join(left.ty, right.ty)),
                "-" => (Op::Sub, numeric_join(left.ty, right.ty)),
                "*" => (Op::Mul, numeric_join(left.ty, right.ty)),
                "/" => (Op::Div, numeric_join(left.ty, right.ty)),
                _ => (Op::Rem, numeric_join(left.ty, right.ty)),
            };
            folded(Typed {
                ty,
                node: TypedNode::Apply(op, vec![left, right]),
            })
        }
    }
}

fn check_call(name: &str, args: &[Ast], at: usize, scope: &dyn Scope) -> Result<Typed, String> {
    let column = at + 1;
    let arity = |count: usize| -> Result<(), String> {
        if args.len() == count {
            Ok(())
        } else {
            Err(format!(
                "{name}() takes {count} argument(s) (column {column})"
            ))
        }
    };
    let string_arg = || -> Result<&str, String> {
        match args {
            [Ast::Str(value)] => Ok(value),
            _ => Err(format!("{name}() takes one string (column {column})")),
        }
    };
    match name {
        "option" => {
            let title = string_arg()?;
            let label = scope
                .option(title)
                .ok_or_else(|| format!("unknown option '{title}' (column {column})"))?;
            return Ok(Typed {
                ty: Ty::Str,
                node: TypedNode::ConstStr(label),
            });
        }
        "timer.on" => {
            let timer_name = string_arg()?;
            let id = scope
                .timer(timer_name)
                .ok_or_else(|| format!("unknown timer '{timer_name}' (column {column})"))?;
            return Ok(Typed {
                ty: Ty::Bool,
                node: TypedNode::TimerOn(id),
            });
        }
        _ => {}
    }
    let checked = args
        .iter()
        .map(|arg| check(arg, scope))
        .collect::<Result<Vec<_>, _>>()?;
    let numeric = |args: &[Typed]| args.iter().all(|arg| is_numeric(arg.ty));
    let not_numeric = || format!("{name}() takes numbers (column {column})");
    let (op, ty) = match name {
        "min" | "max" => {
            arity(2)?;
            if !numeric(&checked) {
                return Err(not_numeric());
            }
            let op = if name == "min" { Op::Min } else { Op::Max };
            (op, numeric_join(checked[0].ty, checked[1].ty))
        }
        "clamp" => {
            arity(3)?;
            if !numeric(&checked) {
                return Err(not_numeric());
            }
            let ty = numeric_join(numeric_join(checked[0].ty, checked[1].ty), checked[2].ty);
            (Op::Clamp, ty)
        }
        "abs" | "floor" | "ceil" | "round" | "int" | "float" => {
            arity(1)?;
            if !numeric(&checked) {
                return Err(not_numeric());
            }
            match name {
                "abs" => (Op::Abs, checked[0].ty),
                "floor" => (Op::Floor, Ty::Int),
                "ceil" => (Op::Ceil, Ty::Int),
                "round" => (Op::Round, Ty::Int),
                "int" => (Op::ToInt, Ty::Int),
                _ => (Op::ToFloat, Ty::Float),
            }
        }
        "has" => {
            arity(1)?;
            if checked[0].ty == Ty::Str {
                return Err(format!("has() does not take a string (column {column})"));
            }
            (Op::Has, Ty::Bool)
        }
        _ => return Err(format!("unknown function '{name}' (column {column})")),
    };
    folded(Typed {
        ty,
        node: TypedNode::Apply(op, checked),
    })
}

fn jump_offset(from: usize, to: usize) -> Result<u16, String> {
    u16::try_from(to - from).map_err(|_| "expression too long".to_owned())
}

fn emit(typed: &Typed, ops: &mut Vec<Op>) -> Result<(), String> {
    match &typed.node {
        TypedNode::Const(value) => ops.push(Op::Const(*value)),
        TypedNode::ConstStr(_) => return Err("a string can only be compared with ==".into()),
        TypedNode::Load(id) => ops.push(Op::Load(*id)),
        TypedNode::TimerOn(id) => ops.push(Op::TimerOn(*id)),
        TypedNode::Apply(op, args) => {
            for arg in args {
                emit(arg, ops)?;
            }
            ops.push(*op);
        }
        TypedNode::And(left, right) | TypedNode::Or(left, right) => {
            emit(left, ops)?;
            let jump_at = ops.len();
            ops.push(Op::Jump(0));
            emit(right, ops)?;
            ops.push(Op::ToBool);
            let offset = jump_offset(jump_at + 1, ops.len())?;
            ops[jump_at] = if matches!(typed.node, TypedNode::And(..)) {
                Op::AndJump(offset)
            } else {
                Op::OrJump(offset)
            };
        }
        TypedNode::Ternary(cond, then, otherwise) => {
            emit(cond, ops)?;
            let branch_at = ops.len();
            ops.push(Op::JumpIfFalse(0));
            emit(then, ops)?;
            if then.ty == Ty::Int && typed.ty == Ty::Float {
                ops.push(Op::ToFloat);
            }
            let skip_at = ops.len();
            ops.push(Op::Jump(0));
            ops[branch_at] = Op::JumpIfFalse(jump_offset(branch_at + 1, ops.len())?);
            emit(otherwise, ops)?;
            if otherwise.ty == Ty::Int && typed.ty == Ty::Float {
                ops.push(Op::ToFloat);
            }
            ops[skip_at] = Op::Jump(jump_offset(skip_at + 1, ops.len())?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::{self, prop, timer};

    struct TestScope;

    impl Scope for TestScope {
        fn prop(&self, name: &str) -> Option<(PropId, Ty)> {
            names::prop_by_name(name)
        }

        fn timer(&self, name: &str) -> Option<TimerId> {
            names::game_timer_by_name(name)
        }

        fn option(&self, title: &str) -> Option<String> {
            (title == "판정 위치").then(|| "위".to_owned())
        }
    }

    struct TestValues;

    impl Values for TestValues {
        fn value(&self, id: PropId) -> Slot {
            match id {
                prop::SCORE_EX => Slot::Int(1234),
                prop::GAUGE_VALUE => Slot::Float(72.5),
                prop::JUDGE_LAST => Slot::Enum(0),
                prop::JUDGE_LAST_FAST => Slot::Bool(true),
                _ => Slot::None,
            }
        }

        fn timer_on(&self, id: TimerId) -> bool {
            id == timer::JUDGE
        }
    }

    fn run(source: &str) -> Slot {
        let compiled = compile(source, &TestScope).unwrap();
        eval(&compiled.ops, &TestValues)
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(run("1 + 2 * 3"), Slot::Int(7));
        assert_eq!(run("(1 + 2) * 3"), Slot::Int(9));
        assert_eq!(run("7 / 2"), Slot::Int(3));
        assert_eq!(run("7 / 2.0"), Slot::Float(3.5));
        assert_eq!(run("-score.ex + 1"), Slot::Int(-1233));
        assert_eq!(run("score.ex % 100"), Slot::Int(34));
    }

    #[test]
    fn division_by_zero_is_zero() {
        assert_eq!(run("score.ex / 0"), Slot::Int(0));
        assert_eq!(run("gauge.value / 0"), Slot::Float(0.0));
    }

    #[test]
    fn enum_literals_resolve_from_other_side() {
        assert_eq!(run("judge.last == pgreat"), Slot::Bool(true));
        assert_eq!(run("great == judge.last"), Slot::Bool(false));
        assert!(compile("judge.last == nonsense", &TestScope).is_err());
    }

    #[test]
    fn logic_short_circuits() {
        assert_eq!(run("judge.last-fast && score.ex > 1000"), Slot::Bool(true));
        assert_eq!(
            run("judge.last-slow || timer.on(\"judge\")"),
            Slot::Bool(true)
        );
        assert_eq!(run("judge.has-bad && true"), Slot::Bool(false));
    }

    #[test]
    fn missing_values_compare_false() {
        assert_eq!(run("best.ex > 0"), Slot::Bool(false));
        assert_eq!(run("best.ex + 1"), Slot::None);
        assert_eq!(run("has(best.ex)"), Slot::Bool(false));
        assert_eq!(run("has(score.ex)"), Slot::Bool(true));
    }

    #[test]
    fn options_fold_to_constants() {
        let compiled = compile("option(\"판정 위치\") == \"위\"", &TestScope).unwrap();
        assert_eq!(compiled.constant(), Some(Slot::Bool(true)));
        let compiled = compile(
            "option(\"판정 위치\") == \"가운데\" && judge.last-fast",
            &TestScope,
        )
        .unwrap();
        assert_eq!(compiled.constant(), Some(Slot::Bool(false)));
        let compiled = compile(
            "option(\"판정 위치\") == \"위\" && judge.last-fast",
            &TestScope,
        )
        .unwrap();
        assert_eq!(compiled.ops, vec![Op::Load(prop::JUDGE_LAST_FAST)]);
    }

    #[test]
    fn ternary_and_functions() {
        assert_eq!(run("score.ex > 1000 ? 1 : 2.5"), Slot::Float(1.0));
        assert_eq!(run("clamp(score.ex, 0, 100)"), Slot::Int(100));
        assert_eq!(run("floor(gauge.value)"), Slot::Int(72));
        assert_eq!(run("int(gauge.value * 10) % 10"), Slot::Int(5));
        assert_eq!(run("max(1, 2.5)"), Slot::Float(2.5));
    }

    #[test]
    fn hyphenated_names_and_subtraction() {
        assert_eq!(run("score.ex - 1000"), Slot::Int(234));
        assert!(compile("score.count.empty-poor", &TestScope).is_ok());
    }

    #[test]
    fn rejects_bad_input() {
        for source in [
            "score.ex +",
            "unknown.name",
            "score.ex = 1",
            "judge.last-fast + 1",
            "chart.title",
            "\"a\"",
            "min(1)",
        ] {
            assert!(compile(source, &TestScope).is_err(), "{source}");
        }
    }

    #[test]
    fn deep_expressions_hit_the_stack_limit() {
        let mut source = String::from("score.ex");
        for _ in 0..20 {
            source = format!("score.ex + ({source})");
        }
        assert!(compile(&source, &TestScope).is_err());
    }

    #[test]
    fn validate_rejects_broken_code() {
        assert!(!validate(&[]));
        assert!(!validate(&[Op::Add]));
        assert!(!validate(&[Op::Const(Slot::Int(1)), Op::Jump(5)]));
        assert!(validate(&[Op::Const(Slot::Int(1))]));
        assert_eq!(eval(&[Op::Add], &NoValues), Slot::None);
    }

    #[test]
    fn compiled_code_validates() {
        for source in [
            "judge.last-fast && score.ex > 1000 || judge.last == great",
            "score.ex > 10 ? (gauge.value > 50 ? 1 : 2) : 3.5",
        ] {
            let compiled = compile(source, &TestScope).unwrap();
            assert!(validate(&compiled.ops), "{source}");
        }
    }
}
