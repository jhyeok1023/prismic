use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::SkinError;
use crate::csv::{Line, lex};
use crate::path::PathResolver;
use crate::text::{decode_skin_text, read_skin_text_file};

const MAX_INCLUDE_DEPTH: usize = 16;
// 깊이 한도만으로는 같은 파일을 여러 갈래로 include하는 팬아웃(6^15회 읽기)을 못 막는다.
// 일반 LR2 스킨은 include가 수십 개, 줄이 1만 미만이라 각각 20배·100배 여유를 둔다.
const MAX_INCLUDE_COUNT: usize = 1024;
const MAX_TOTAL_LINES: usize = 1_000_000;

/// 로드 시점 op 값. 커스텀 옵션 op는 고른 것만 참, 나머지 커스텀 op는 거짓이다.
pub(crate) struct OpTable {
    pub(crate) custom: BTreeMap<i32, bool>,
    pub(crate) system: BTreeSet<i32>,
    pub(crate) disabled: BTreeSet<i32>,
    pub(crate) unknown: BTreeSet<i32>,
}

impl OpTable {
    /// 음수 op는 부정이다(beatoraja `LR2SkinLoader.isConditionEnabled`). 0은 조건 없음.
    pub(crate) fn is_enabled(&mut self, op: i32) -> bool {
        if op == 0 {
            return true;
        }
        let id = op.saturating_abs();
        let on = match self.custom.get(&id) {
            Some(&on) => on,
            None if self.system.contains(&id) => true,
            None if self.disabled.contains(&id) => false,
            None => {
                self.unknown.insert(id);
                false
            }
        };
        if op > 0 { on } else { !on }
    }
}

struct Branch {
    parent_active: bool,
    matched: bool,
    active: bool,
}

/// `#IF` 계열을 평가하고 `#INCLUDE`를 펼쳐서, 활성 분기의 줄만 순서대로 돌려준다.
///
/// beatoraja는 `#IF` 중첩을 지원하지 않지만(스택 없음) 여기서는 스택으로 처리한다.
/// 중첩이 없는 스킨에서는 결과가 같다.
pub(crate) struct Expander<'a> {
    pub(crate) ops: &'a mut OpTable,
    pub(crate) resolver: &'a PathResolver<'a>,
    branches: Vec<Branch>,
    include_stack: Vec<PathBuf>,
    include_count: usize,
    total_lines: usize,
    output: Vec<Line>,
}

impl<'a> Expander<'a> {
    pub(crate) fn new(ops: &'a mut OpTable, resolver: &'a PathResolver<'a>) -> Self {
        Self {
            ops,
            resolver,
            branches: Vec::new(),
            include_stack: Vec::new(),
            include_count: 0,
            total_lines: 0,
            output: Vec::new(),
        }
    }

    pub(crate) fn expand_file(mut self, path: &Path) -> Result<Vec<Line>, SkinError> {
        self.include(path)?;
        if !self.branches.is_empty() {
            log::warn!("{}: {} unclosed #IF", path.display(), self.branches.len());
        }
        Ok(self.output)
    }

    fn include(&mut self, path: &Path) -> Result<(), SkinError> {
        if self.include_stack.len() >= MAX_INCLUDE_DEPTH {
            return Err(SkinError::IncludeTooDeep(path.to_path_buf()));
        }
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if self.include_stack.contains(&canonical) {
            return Err(SkinError::IncludeCycle(path.to_path_buf()));
        }
        let bytes = read_skin_text_file(path).map_err(|source| SkinError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let lines = lex(&decode_skin_text(&bytes), &Rc::new(path.to_path_buf()));
        self.include_count += 1;
        self.total_lines = self.total_lines.saturating_add(lines.len());
        if self.include_count > MAX_INCLUDE_COUNT || self.total_lines > MAX_TOTAL_LINES {
            return Err(SkinError::IncludeLimit(path.to_path_buf()));
        }
        self.include_stack.push(canonical);
        for line in lines {
            self.process(line)?;
        }
        self.include_stack.pop();
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.branches.last().is_none_or(|branch| branch.active)
    }

    fn process(&mut self, line: Line) -> Result<(), SkinError> {
        match line.command.as_str() {
            "IF" => {
                let parent_active = self.is_active();
                let active = parent_active && self.evaluate(&line);
                self.branches.push(Branch {
                    parent_active,
                    matched: active,
                    active,
                });
            }
            "ELSEIF" => {
                let Some(branch) = self.branches.last() else {
                    warn_unbalanced(&line);
                    return Ok(());
                };
                let can_enter = branch.parent_active && !branch.matched;
                let active = can_enter && self.evaluate(&line);
                if let Some(branch) = self.branches.last_mut() {
                    branch.active = active;
                    branch.matched |= active;
                }
            }
            "ELSE" => match self.branches.last_mut() {
                Some(branch) => {
                    branch.active = branch.parent_active && !branch.matched;
                    branch.matched = true;
                }
                None => warn_unbalanced(&line),
            },
            "ENDIF" => {
                if self.branches.pop().is_none() {
                    warn_unbalanced(&line);
                }
            }
            _ if !self.is_active() => {}
            // beatoraja `LR2SkinLoader.loadSkin0`처럼 뒤에 오는 `#IF`가 보도록 op 값을 바로 바꾼다.
            // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinLoader.java
            "SETOPTION" => {
                let op = line.int(1);
                if op != 0 {
                    self.ops
                        .custom
                        .insert(op.saturating_abs(), line.int(2) >= 1);
                }
            }
            "INCLUDE" => match self.resolver.resolve(line.text(1)) {
                Some(path) => self.include(&path)?,
                None => log::warn!(
                    "{}:{}: #INCLUDE file not found: {}",
                    line.file.display(),
                    line.line_number,
                    line.text(1)
                ),
            },
            _ => self.output.push(line),
        }
        Ok(())
    }

    /// 필드는 AND다. 빈 필드는 건너뛰고, 숫자 이외 문자를 뺀 뒤 수가 아니면 거짓이다
    /// (beatoraja `LR2SkinLoader.evaluateCondition`).
    fn evaluate(&mut self, line: &Line) -> bool {
        let mut all = true;
        for field in line.fields.iter().skip(1) {
            let field = field.trim();
            if field.is_empty() {
                continue;
            }
            let digits: String = field
                .chars()
                .map(|ch| if ch == '!' { '-' } else { ch })
                .filter(|ch| ch.is_ascii_digit() || *ch == '-')
                .collect();
            match digits.parse::<i32>().ok() {
                Some(op) => all &= self.ops.is_enabled(op),
                None => return false,
            }
        }
        all
    }
}

fn warn_unbalanced(line: &Line) {
    log::warn!(
        "{}:{}: #{} without #IF",
        line.file.display(),
        line.line_number,
        line.command
    );
}
