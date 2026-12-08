//! 페이스메이커(IIDX ターゲットスコアグラフ).
//! 목록은 LITONE5 곡 선택 스킨의 타깃 목록(beatoraja 기본 `targetlist`)과 같고, 고정 비율 단계는 beatoraja
//! `StaticTargetProperty`의 1/27 단위다(사용자 결정). NEXT는 IIDX 31 공식 도움말의 정의를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/TargetProperty.java
//! https://p.eagate.573.jp/game/2dx/31/howto/play/score_graph.html

/// DJ LEVEL 경계(1/9)와 그 사이 ±단계(1/27), NEXT의 A+·AA+·AAA+(경계 사이 중간, 1/18)를 모두 나타내는 단위.
const PARTS: u64 = 54;

/// PACEMAKER NEXT가 고르는 단계. 최고 기록보다 높은 첫 단계를 고른다.
/// A+는 A와 AA의 중간, AAA+는 AAA와 이론값의 중간, DJ AUTO는 이론값이다(공식 도움말).
const NEXT_STEPS: [(u64, &str); 7] = [
    (36, "PACEMAKER NEXT A"),
    (39, "PACEMAKER NEXT A+"),
    (42, "PACEMAKER NEXT AA"),
    (45, "PACEMAKER NEXT AA+"),
    (48, "PACEMAKER NEXT AAA"),
    (51, "PACEMAKER NEXT AAA+"),
    (PARTS, "PACEMAKER NEXT DJ AUTO"),
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Target {
    AMinus,
    A,
    APlus,
    AaMinus,
    Aa,
    AaPlus,
    AaaMinus,
    Aaa,
    AaaPlus,
    Max,
    #[default]
    Next,
}

/// 곡을 읽을 때 정한 타깃. 플레이 중에는 바뀌지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TargetScore {
    pub ex_score: u32,
    /// 스킨 문자 1(beatoraja `STRING_RIVAL`)로 보여 주는 이름.
    pub name: &'static str,
}

impl Default for TargetScore {
    fn default() -> Self {
        Target::default().score(None, 0)
    }
}

impl Target {
    /// 스킨 목록 순서다. 위치가 버튼 77(타깃)의 그림 칸 번호다.
    const ALL: [Target; 11] = [
        Target::AMinus,
        Target::A,
        Target::APlus,
        Target::AaMinus,
        Target::Aa,
        Target::AaPlus,
        Target::AaaMinus,
        Target::Aaa,
        Target::AaaPlus,
        Target::Max,
        Target::Next,
    ];

    /// `ALL`에서 다음 타깃. 마지막 다음은 처음이다.
    pub(crate) fn next(self) -> Self {
        Self::ALL[(self.skin_index() + 1) % Self::ALL.len()]
    }

    /// 스킨 버튼 77의 값(곡 선택 타깃 목록의 그림 칸).
    pub(crate) fn skin_index(self) -> usize {
        Self::ALL
            .iter()
            .position(|&target| target == self)
            .unwrap_or(0)
    }

    /// 설정 파일에 쓰는 이름.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::AMinus => "a-",
            Self::A => "a",
            Self::APlus => "a+",
            Self::AaMinus => "aa-",
            Self::Aa => "aa",
            Self::AaPlus => "aa+",
            Self::AaaMinus => "aaa-",
            Self::Aaa => "aaa",
            Self::AaaPlus => "aaa+",
            Self::Max => "max",
            Self::Next => "next",
        }
    }

    /// `name`의 반대. 모르는 이름이면 `None`이다.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|target| target.name() == name)
    }

    /// 고정 단계의 (최대 EX에 대한 비율 × 54, 이름). NEXT는 `None`이다.
    fn fixed(self) -> Option<(u64, &'static str)> {
        let twenty_sevenths = |n: u64| n * PARTS / 27;
        Some(match self {
            Self::AMinus => (twenty_sevenths(17), "PACEMAKER A-"),
            Self::A => (twenty_sevenths(18), "PACEMAKER A"),
            Self::APlus => (twenty_sevenths(19), "PACEMAKER A+"),
            Self::AaMinus => (twenty_sevenths(20), "PACEMAKER AA-"),
            Self::Aa => (twenty_sevenths(21), "PACEMAKER AA"),
            Self::AaPlus => (twenty_sevenths(22), "PACEMAKER AA+"),
            Self::AaaMinus => (twenty_sevenths(23), "PACEMAKER AAA-"),
            Self::Aaa => (twenty_sevenths(24), "PACEMAKER AAA"),
            Self::AaaPlus => (twenty_sevenths(25), "PACEMAKER AAA+"),
            Self::Max => (PARTS, "PACEMAKER MAX"),
            Self::Next => return None,
        })
    }

    /// `best_ex_score`는 이 플레이 전 최고 기록(없으면 `None`), `max_ex_score`는 노트 수 × 2다.
    /// 기록이 없으면 NEXT는 0점보다 높은 첫 단계(A)다.
    pub(crate) fn score(self, best_ex_score: Option<u32>, max_ex_score: u32) -> TargetScore {
        let (parts, name) = self.fixed().unwrap_or_else(|| {
            let best = best_ex_score.unwrap_or(0);
            // IIDX 자료에 최고 기록이 단계와 같을 때의 규칙이 없어 beatoraja `NextRankTargetProperty`처럼 다음 단계로 간다.
            NEXT_STEPS
                .into_iter()
                .find(|&(parts, _)| best < ceil_parts(max_ex_score, parts))
                .unwrap_or(NEXT_STEPS[NEXT_STEPS.len() - 1])
        });
        TargetScore {
            ex_score: ceil_parts(max_ex_score, parts),
            name,
        }
    }
}

/// 스킨 글자 텍스처를 미리 고를 때 쓰는, 나올 수 있는 모든 타깃 이름.
pub(crate) fn all_target_names() -> impl Iterator<Item = &'static str> {
    Target::ALL
        .into_iter()
        .filter_map(|target| target.fixed().map(|(_, name)| name))
        .chain(NEXT_STEPS.into_iter().map(|(_, name)| name))
}

/// 그 단계를 넘는 최소 점수이므로 올림이다(beatoraja `Math.ceil`, `result::dj_level`과 같은 경계).
fn ceil_parts(max_ex_score: u32, parts: u64) -> u32 {
    (u64::from(max_ex_score) * parts).div_ceil(PARTS) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::result::dj_level;

    #[test]
    fn dj_level_targets_are_lowest_scores_of_each_dj_level() {
        for max in [1000, 1001, 1777, 2000, 3999] {
            for (target, level) in [(Target::Aaa, 0), (Target::Aa, 1), (Target::A, 2)] {
                let score = target.score(None, max).ex_score;
                assert_eq!(dj_level(score, max), level, "{target:?} {max}");
                assert_eq!(dj_level(score - 1, max), level + 1, "{target:?} {max}");
            }
        }
        // 2000 × 8/9 = 1777.7… → 1778.
        assert_eq!(Target::Aaa.score(Some(100), 2000).ex_score, 1778);
        assert_eq!(Target::Aaa.score(None, 2000).name, "PACEMAKER AAA");
    }

    #[test]
    fn plus_minus_targets_are_twenty_sevenths() {
        // 2700 × 17/27 = 1700, 25/27 = 2500.
        assert_eq!(Target::AMinus.score(None, 2700).ex_score, 1700);
        assert_eq!(Target::AaaPlus.score(None, 2700).ex_score, 2500);
        // 1000 × 22/27 = 814.8… → 815.
        assert_eq!(Target::AaPlus.score(None, 1000).ex_score, 815);
        assert_eq!(Target::Max.score(None, 1000).ex_score, 1000);
    }

    #[test]
    fn next_picks_first_step_above_best() {
        let next = |best| Target::Next.score(best, 1800);
        // 1800 × 12/18 = 1200, 13/18 = 1300.
        assert_eq!(next(None).name, "PACEMAKER NEXT A");
        assert_eq!(next(None).ex_score, 1200);
        assert_eq!(next(Some(1199)).ex_score, 1200);
        assert_eq!(next(Some(1200)).name, "PACEMAKER NEXT A+");
        assert_eq!(next(Some(1200)).ex_score, 1300);
        assert_eq!(next(Some(1699)).name, "PACEMAKER NEXT AAA+");
        assert_eq!(next(Some(1700)).name, "PACEMAKER NEXT DJ AUTO");
        assert_eq!(next(Some(1800)).ex_score, 1800);
    }

    #[test]
    fn names_round_trip_and_cycle_in_skin_order() {
        for target in Target::ALL {
            assert_eq!(Target::from_name(target.name()), Some(target));
        }
        assert_eq!(Target::from_name("my-best"), None);
        assert_eq!(Target::AMinus.skin_index(), 0);
        assert_eq!(Target::Max.skin_index(), 9);
        assert_eq!(Target::Next.skin_index(), 10);
        assert_eq!(Target::AMinus.next(), Target::A);
        assert_eq!(Target::Next.next(), Target::AMinus);
    }

    #[test]
    fn every_target_name_is_listed() {
        let names: Vec<_> = all_target_names().collect();
        for target in Target::ALL {
            for best in [None, Some(0), Some(1300), Some(1800)] {
                assert!(names.contains(&target.score(best, 1800).name));
            }
        }
    }
}
