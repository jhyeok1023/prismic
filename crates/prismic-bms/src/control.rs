use crate::lex::{Line, LineKind};
use crate::rng::SplitMix64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Branch {
    OutsideIf,
    Taking,
    /// `matched`가 true면 같은 #IF 사슬에서 이미 한 블록을 적용했다.
    Skipping {
        matched: bool,
    },
}

#[derive(Debug)]
struct Frame {
    value: u64,
    branch: Branch,
    /// 이 프레임이 생길 때 바깥이 활성이었는지. 비활성 영역의 #RANDOM은 난수를 뽑지 않는다.
    enclosing_active: bool,
    /// #RANDOM 없이 나온 #IF를 담는 프레임. #ENDIF에서 사라진다.
    orphan_if: bool,
}

impl Frame {
    fn is_active(&self) -> bool {
        self.enclosing_active && !self.orphan_if && !matches!(self.branch, Branch::Skipping { .. })
    }
}

/// 제어 구문을 평가해서 적용될 줄만 돌려준다. 제어 구문 줄 자체는 돌려주지 않는다.
/// https://hitkey.bms.ms/cmds.htm#RANDOM
pub(crate) fn evaluate<'a>(lines: Vec<Line<'a>>, rng: &mut SplitMix64) -> Vec<Line<'a>> {
    let mut frames: Vec<Frame> = Vec::new();
    let mut switch_depth: usize = 0;
    let mut active_lines = Vec::with_capacity(lines.len());

    for line in lines {
        let LineKind::Header { name, args } = &line.kind else {
            if switch_depth == 0 && is_active(&frames) {
                active_lines.push(line);
            }
            continue;
        };
        let line_no = line.line_no;
        match name.as_str() {
            "SWITCH" | "SETSWITCH" => {
                if switch_depth == 0 {
                    log::warn!(
                        "line {line_no}: #SWITCH is not supported; ignoring everything until #ENDSW"
                    );
                }
                switch_depth += 1;
            }
            "ENDSW" => switch_depth = switch_depth.saturating_sub(1),
            _ if switch_depth > 0 => {}
            "RANDOM" | "SETRANDOM" => {
                // #IF 밖에서 새 #RANDOM이 나오면 #ENDRANDOM을 빠뜨린 것으로 보고 앞 블록을 닫는다.
                // #IF 안이면 중첩이다. https://hitkey.bms.ms/cmds.htm#ENDRANDOM
                if frames
                    .last()
                    .is_some_and(|frame| !frame.orphan_if && frame.branch == Branch::OutsideIf)
                {
                    frames.pop();
                }
                let enclosing_active = is_active(&frames);
                let max = parse_random_max(args, line_no);
                let value = match (enclosing_active, name.as_str()) {
                    (false, _) => 0,
                    (true, "RANDOM") => rng.next_in_one_to(max),
                    (true, _) => max,
                };
                frames.push(Frame {
                    value,
                    branch: Branch::OutsideIf,
                    enclosing_active,
                    orphan_if: false,
                });
            }
            "IF" => {
                let label = parse_label(args, line_no);
                match frames.last_mut() {
                    Some(frame) if !frame.orphan_if => {
                        // #ENDIF가 빠져도 같은 #RANDOM 안의 다음 #IF가 앞 #IF를 닫는다.
                        frame.branch = if Some(frame.value) == label {
                            Branch::Taking
                        } else {
                            Branch::Skipping { matched: false }
                        };
                    }
                    _ => {
                        // https://hitkey.bms.ms/cmds.htm#IF : #RANDOM 밖의 #IF는 정해진 규칙이 없다.
                        // LR2처럼 내용을 무시한다.
                        log::warn!("line {line_no}: #IF outside #RANDOM; ignoring its body");
                        frames.push(Frame {
                            value: 0,
                            branch: Branch::Skipping { matched: true },
                            enclosing_active: false,
                            orphan_if: true,
                        });
                    }
                }
            }
            "ELSEIF" => {
                let label = parse_label(args, line_no);
                if let Some(frame) = frames.last_mut() {
                    frame.branch = match frame.branch {
                        Branch::Taking => Branch::Skipping { matched: true },
                        Branch::Skipping { matched: false } if Some(frame.value) == label => {
                            Branch::Taking
                        }
                        other => other,
                    };
                }
            }
            "ELSE" => {
                if let Some(frame) = frames.last_mut() {
                    frame.branch = match frame.branch {
                        Branch::Taking => Branch::Skipping { matched: true },
                        Branch::Skipping { matched: false } => Branch::Taking,
                        other => other,
                    };
                }
            }
            "ENDIF" => match frames.last_mut() {
                Some(frame) if frame.orphan_if => {
                    frames.pop();
                }
                Some(frame) => frame.branch = Branch::OutsideIf,
                None => log::warn!("line {line_no}: #ENDIF without matching #IF"),
            },
            "ENDRANDOM" => {
                while frames.last().is_some_and(|frame| frame.orphan_if) {
                    frames.pop();
                }
                if frames.pop().is_none() {
                    log::warn!("line {line_no}: #ENDRANDOM without matching #RANDOM");
                }
            }
            "CASE" | "SKIP" | "DEF" => {
                log::warn!("line {line_no}: #{name} outside #SWITCH; ignoring");
            }
            _ => {
                if is_active(&frames) {
                    active_lines.push(line);
                }
            }
        }
    }
    active_lines
}

/// #RANDOM 안이지만 #IF 밖인 줄은 공통 부분으로 보고 적용한다.
/// https://hitkey.bms.ms/cmds.htm#RANDOM 의 "orphanized common part" 설명을 따른다(LR2는 무시한다).
fn is_active(frames: &[Frame]) -> bool {
    frames.last().is_none_or(Frame::is_active)
}

fn parse_random_max(args: &str, line_no: usize) -> u64 {
    match args.parse::<u64>() {
        Ok(max) if max > 0 => max,
        _ => {
            log::warn!("line {line_no}: invalid #RANDOM value {args:?}; using 1");
            1
        }
    }
}

fn parse_label(args: &str, line_no: usize) -> Option<u64> {
    let label = args.parse().ok();
    if label.is_none() {
        log::warn!("line {line_no}: invalid #IF value {args:?}");
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::lex;

    fn active_titles(source: &str, seed: u64) -> Vec<String> {
        let lines = lex(source);
        evaluate(lines, &mut SplitMix64::new(seed))
            .into_iter()
            .filter_map(|line| match line.kind {
                LineKind::Header { name, args } if name == "TITLE" => Some(args.to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn setrandom_selects_matching_branch_with_elseif_and_else() {
        let source = "#SETRANDOM 2\n#IF 1\n#TITLE a\n#ELSEIF 2\n#TITLE b\n#ELSEIF 2\n#TITLE c\n#ELSE\n#TITLE d\n#ENDIF\n#ENDRANDOM\n";
        assert_eq!(active_titles(source, 0), vec!["b"]);
        let source = "#SETRANDOM 3\n#IF 1\n#TITLE a\n#ELSEIF 2\n#TITLE b\n#ELSE\n#TITLE d\n#ENDIF\n#ENDRANDOM\n";
        assert_eq!(active_titles(source, 0), vec!["d"]);
    }

    #[test]
    fn nested_random_inside_taken_branch() {
        let source = "#SETRANDOM 1\n#IF 1\n#SETRANDOM 2\n#IF 2\n#TITLE inner\n#ENDIF\n#ENDRANDOM\n#TITLE outer\n#ENDIF\n#ENDRANDOM\n#TITLE after\n";
        assert_eq!(active_titles(source, 0), vec!["inner", "outer", "after"]);
    }

    #[test]
    fn nested_random_inside_skipped_branch_stays_inactive() {
        let source = "#SETRANDOM 2\n#IF 1\n#SETRANDOM 1\n#IF 1\n#TITLE inner\n#ENDIF\n#ENDRANDOM\n#ENDIF\n#ENDRANDOM\n#TITLE after\n";
        assert_eq!(active_titles(source, 0), vec!["after"]);
    }

    #[test]
    fn orphan_if_is_ignored() {
        let source = "#IF 1\n#TITLE orphan\n#ENDIF\n#TITLE after\n";
        assert_eq!(active_titles(source, 0), vec!["after"]);
    }

    #[test]
    fn missing_endif_is_closed_by_next_if() {
        let source = "#SETRANDOM 2\n#IF 1\n#TITLE a\n#IF 2\n#TITLE b\n#ENDRANDOM\n#TITLE after\n";
        assert_eq!(active_titles(source, 0), vec!["b", "after"]);
    }

    #[test]
    fn common_lines_inside_random_outside_if_apply() {
        let source = "#SETRANDOM 2\n#TITLE common\n#IF 1\n#TITLE a\n#ENDIF\n#ENDRANDOM\n";
        assert_eq!(active_titles(source, 0), vec!["common"]);
    }

    #[test]
    fn random_without_endrandom_is_closed_by_next_random() {
        let source = "#SETRANDOM 1\n#IF 1\n#TITLE a\n#ENDIF\n#SETRANDOM 2\n#IF 2\n#TITLE b\n#ENDIF\n#TITLE after\n";
        assert_eq!(active_titles(source, 0), vec!["a", "b", "after"]);
    }

    #[test]
    fn switch_block_is_skipped() {
        let source = "#SWITCH 2\n#CASE 2\n#TITLE inside\n#SKIP\n#ENDSW\n#TITLE after\n";
        assert_eq!(active_titles(source, 0), vec!["after"]);
    }

    #[test]
    fn random_is_reproducible_with_seed() {
        let source = "#RANDOM 1000\n#IF 1\n#TITLE one\n#ELSE\n#TITLE other\n#ENDIF\n#ENDRANDOM\n";
        for seed in 0..20 {
            assert_eq!(active_titles(source, seed), active_titles(source, seed));
        }
        let differing = (0..20)
            .map(|seed| active_titles("#RANDOM 2\n#IF 1\n#TITLE one\n#ENDIF\n", seed))
            .collect::<Vec<_>>();
        assert!(differing.iter().any(Vec::is_empty));
        assert!(differing.iter().any(|titles| !titles.is_empty()));
    }
}
