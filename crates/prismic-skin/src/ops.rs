//! 플레이 중에 값이 바뀌는 LR2 op 번호. 번호는 beatoraja `SkinProperty`의 OPTION_* 상수와 같다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java
//!
//! 여기 없는 op는 로드 때 한 번만 평가한다(커스텀 옵션과 `SystemOps`).

/// 마지막 판정이 PGREAT. 242~246은 같은 순서로 GREAT, GOOD, BAD, POOR, 空POOR다.
/// beatoraja는 241만 구현하지만 `SkinProperty`의 OPTION_1P_GREAT~OPTION_1P_MISS 번호 순서를 따라 나머지도 같은 뜻으로 본다.
pub const NOW_JUDGE_1P_PGREAT: i32 = 241;
pub const NOW_JUDGE_1P_EMPTY_POOR: i32 = 246;
/// 마지막 판정이 PGREAT이 아니고 FAST였다.
pub const NOW_JUDGE_1P_FAST: i32 = 1242;
/// 마지막 판정이 PGREAT이 아니고 SLOW였다.
pub const NOW_JUDGE_1P_SLOW: i32 = 1243;
/// 지금까지 GOOD이 하나 이상 있다.
pub const GOOD_EXISTS: i32 = 2243;
pub const BAD_EXISTS: i32 = 2244;
/// POOR(空POOR 제외)가 하나 이상 있다.
pub const POOR_EXISTS: i32 = 2245;

/// 게이지가 최댓값(100%)이다. beatoraja `BooleanPropertyFactory`의 `gauge_1p_100`(`GaugeDrawCondition(10)`).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/property/BooleanPropertyFactory.java
pub const GAUGE_1P_100: i32 = 240;

/// 지금까지 판정한 노트 기준 DJ LEVEL. 200 = AAA … 207 = F(beatoraja `createNowRank`).
pub const NOW_RANK_1P_AAA: i32 = 200;
pub const NOW_RANK_1P_F: i32 = 207;
/// 게이지가 최댓값의 0~10% … 90~100% 구간이다(beatoraja `GaugeDrawCondition(0..9)`).
pub const GAUGE_1P_RANGE_FIRST: i32 = 230;
pub const GAUGE_1P_RANGE_LAST: i32 = 239;

/// `op`(부호 무시)가 플레이 중에 평가해야 하는 op면 참.
/// START를 누르고 있다(레인 커버를 움직일 수 있다).
pub const LANECOVER_CHANGING: i32 = 270;
pub const LANECOVER_ON: i32 = 271;
pub const LIFT_ON: i32 = 272;

pub fn is_runtime_op(op: i32) -> bool {
    let id = op.saturating_abs();
    (NOW_JUDGE_1P_PGREAT..=NOW_JUDGE_1P_EMPTY_POOR).contains(&id)
        || id == NOW_JUDGE_1P_FAST
        || id == NOW_JUDGE_1P_SLOW
        || (GOOD_EXISTS..=POOR_EXISTS).contains(&id)
        || id == GAUGE_1P_100
        || (NOW_RANK_1P_AAA..=NOW_RANK_1P_F).contains(&id)
        || (GAUGE_1P_RANGE_FIRST..=GAUGE_1P_RANGE_LAST).contains(&id)
        || (LANECOVER_CHANGING..=LIFT_ON).contains(&id)
}
