//! 이징 함수(docs/skin-format.md 부록 A). 식은 Robert Penner 이징 함수이고 이름 구성은 osu-framework `Easing`과 맞췄다.
//! https://easings.net/

use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ease {
    Linear,
    /// 구간 동안 앞 값을 유지한다.
    Step,
    In(Curve),
    Out(Curve),
    InOut(Curve),
    OutPow10,
    /// `out-elastic`의 진동을 절반으로 줄인 것.
    OutElasticHalf,
    /// `out-elastic`의 진동을 4분의 1로 줄인 것.
    OutElasticQuarter,
    CubicBezier([f32; 4]),
    Steps(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    Quad,
    Cubic,
    Quart,
    Quint,
    Sine,
    Expo,
    Circ,
    Back,
    Elastic,
    Bounce,
}

const CURVES: [(&str, Curve); 10] = [
    ("quad", Curve::Quad),
    ("cubic", Curve::Cubic),
    ("quart", Curve::Quart),
    ("quint", Curve::Quint),
    ("sine", Curve::Sine),
    ("expo", Curve::Expo),
    ("circ", Curve::Circ),
    ("back", Curve::Back),
    ("elastic", Curve::Elastic),
    ("bounce", Curve::Bounce),
];

/// `steps(n)`의 n 상한.
const MAX_STEPS: u16 = 1000;

impl Ease {
    /// 이징 이름을 읽는다.
    ///
    /// # Errors
    ///
    /// 모르는 이름, `cubic-bezier`의 x가 0~1 밖, `steps`의 n이 1~1000 밖.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        match text {
            "linear" => return Ok(Self::Linear),
            "step" => return Ok(Self::Step),
            "out-pow10" => return Ok(Self::OutPow10),
            "out-elastic-half" => return Ok(Self::OutElasticHalf),
            "out-elastic-quarter" => return Ok(Self::OutElasticQuarter),
            _ => {}
        }
        if let Some(args) = function_args(text, "cubic-bezier") {
            let numbers = parse_numbers(args)?;
            let [x1, y1, x2, y2] = numbers[..] else {
                return Err("cubic-bezier takes 4 numbers".into());
            };
            if !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) {
                return Err("cubic-bezier x values must be within 0..1".into());
            }
            return Ok(Self::CubicBezier([x1, y1, x2, y2]));
        }
        if let Some(args) = function_args(text, "steps") {
            let count: u16 = args
                .trim()
                .parse()
                .map_err(|_| "steps takes one integer".to_owned())?;
            if !(1..=MAX_STEPS).contains(&count) {
                return Err(format!("steps must be within 1..{MAX_STEPS}"));
            }
            return Ok(Self::Steps(count));
        }
        let (kind, curve_name) = if let Some(rest) = text.strip_prefix("in-out-") {
            (2, rest)
        } else if let Some(rest) = text.strip_prefix("in-") {
            (0, rest)
        } else if let Some(rest) = text.strip_prefix("out-") {
            (1, rest)
        } else {
            return Err(format!("unknown easing '{text}'"));
        };
        let curve = CURVES
            .iter()
            .find(|(name, _)| *name == curve_name)
            .map(|(_, curve)| *curve)
            .ok_or_else(|| format!("unknown easing '{text}'"))?;
        Ok(match kind {
            0 => Self::In(curve),
            1 => Self::Out(curve),
            _ => Self::InOut(curve),
        })
    }

    /// 진행도 `t`(0~1, 밖이면 자른다)의 보간 비율. `back`·`elastic`은 0~1 밖으로 나갈 수 있다.
    pub fn apply(self, t: f32) -> f32 {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        match self {
            Self::Linear => t,
            Self::Step => 0.0,
            Self::In(curve) => ease_in(curve, t),
            Self::Out(curve) => 1.0 - ease_in(curve, 1.0 - t),
            Self::InOut(curve) => {
                if t < 0.5 {
                    ease_in(curve, 2.0 * t) / 2.0
                } else {
                    1.0 - ease_in(curve, 2.0 - 2.0 * t) / 2.0
                }
            }
            Self::OutPow10 => 1.0 - (1.0 - t).powi(10),
            Self::OutElasticHalf => out_elastic_scaled(t, 0.5),
            Self::OutElasticQuarter => out_elastic_scaled(t, 0.25),
            Self::CubicBezier([x1, y1, x2, y2]) => cubic_bezier(t, x1, y1, x2, y2),
            Self::Steps(count) => {
                let count = f32::from(count);
                (t * count).floor().min(count) / count
            }
        }
    }
}

fn function_args<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.strip_prefix(name)?
        .trim_start()
        .strip_prefix('(')?
        .strip_suffix(')')
}

fn parse_numbers(args: &str) -> Result<Vec<f32>, String> {
    args.split(',')
        .map(|part| {
            part.trim()
                .parse::<f32>()
                .ok()
                .filter(|number| number.is_finite())
                .ok_or_else(|| format!("bad number '{}'", part.trim()))
        })
        .collect()
}

/// 각 곡선의 `in` 형태. `out`·`in-out`은 이것을 뒤집고 이어 붙여 만든다.
fn ease_in(curve: Curve, t: f32) -> f32 {
    match curve {
        Curve::Quad => t * t,
        Curve::Cubic => t * t * t,
        Curve::Quart => t.powi(4),
        Curve::Quint => t.powi(5),
        Curve::Sine => 1.0 - (t * PI / 2.0).cos(),
        Curve::Expo => {
            if t <= 0.0 {
                0.0
            } else {
                2f32.powf(10.0 * t - 10.0)
            }
        }
        Curve::Circ => 1.0 - (1.0 - t * t).max(0.0).sqrt(),
        Curve::Back => {
            const OVERSHOOT: f32 = 1.70158;
            (OVERSHOOT + 1.0) * t * t * t - OVERSHOOT * t * t
        }
        Curve::Elastic => 1.0 - out_elastic_scaled(1.0 - t, 1.0),
        Curve::Bounce => 1.0 - out_bounce(1.0 - t),
    }
}

/// `frequency_scale`가 1이면 Penner `easeOutElastic`이다. 끝점은 정확히 0·1로 맞춘다.
fn out_elastic_scaled(t: f32, frequency_scale: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let period = 2.0 * PI / 3.0;
    2f32.powf(-10.0 * t) * ((t * 10.0 * frequency_scale - 0.75) * period).sin() + 1.0
}

fn out_bounce(t: f32) -> f32 {
    const N: f32 = 7.5625;
    const D: f32 = 2.75;
    if t < 1.0 / D {
        N * t * t
    } else if t < 2.0 / D {
        let t = t - 1.5 / D;
        N * t * t + 0.75
    } else if t < 2.5 / D {
        let t = t - 2.25 / D;
        N * t * t + 0.9375
    } else {
        let t = t - 2.625 / D;
        N * t * t + 0.984375
    }
}

/// CSS `cubic-bezier`. x(s) = t인 s를 뉴턴법으로 찾고, 기울기가 0에 가까우면 이분법으로 찾는다.
/// 반복 횟수가 정해져 있어 할당 없이 끝난다.
fn cubic_bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let bezier = |s: f32, p1: f32, p2: f32| {
        let inv = 1.0 - s;
        3.0 * inv * inv * s * p1 + 3.0 * inv * s * s * p2 + s * s * s
    };
    let slope = |s: f32, p1: f32, p2: f32| {
        let inv = 1.0 - s;
        3.0 * inv * inv * p1 + 6.0 * inv * s * (p2 - p1) + 3.0 * s * s * (1.0 - p2)
    };
    let mut s = t;
    let mut solved = false;
    for _ in 0..8 {
        let error = bezier(s, x1, x2) - t;
        if error.abs() < 1e-6 {
            solved = true;
            break;
        }
        let d = slope(s, x1, x2);
        if d.abs() < 1e-6 {
            break;
        }
        s = (s - error / d).clamp(0.0, 1.0);
    }
    if !solved {
        let (mut low, mut high) = (0.0f32, 1.0f32);
        for _ in 0..24 {
            s = (low + high) / 2.0;
            if bezier(s, x1, x2) < t {
                low = s;
            } else {
                high = s;
            }
        }
    }
    bezier(s, y1, y2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 37] = [
        "linear",
        "step",
        "in-quad",
        "out-quad",
        "in-out-quad",
        "in-cubic",
        "out-cubic",
        "in-out-cubic",
        "in-quart",
        "out-quart",
        "in-out-quart",
        "in-quint",
        "out-quint",
        "in-out-quint",
        "out-pow10",
        "in-sine",
        "out-sine",
        "in-out-sine",
        "in-expo",
        "out-expo",
        "in-out-expo",
        "in-circ",
        "out-circ",
        "in-out-circ",
        "in-back",
        "out-back",
        "in-out-back",
        "in-elastic",
        "out-elastic",
        "in-out-elastic",
        "out-elastic-half",
        "out-elastic-quarter",
        "in-bounce",
        "out-bounce",
        "in-out-bounce",
        "cubic-bezier(0.25, 0.1, 0.25, 1)",
        "steps(4)",
    ];

    #[test]
    fn every_easing_starts_at_zero_and_ends_at_one() {
        for name in NAMES {
            let ease = Ease::parse(name).unwrap();
            assert!(ease.apply(0.0).abs() < 1e-5, "{name} at 0");
            if ease != Ease::Step {
                assert!((ease.apply(1.0) - 1.0).abs() < 1e-5, "{name} at 1");
            }
            for i in 0..=100 {
                assert!(ease.apply(i as f32 / 100.0).is_finite(), "{name}");
            }
        }
    }

    #[test]
    fn lr2_accelerations_match() {
        // LR2 `acc` 1 = t², 2 = 1 − (1 − t)²(기존 `skin_draw` Motion과 같다).
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            assert!((Ease::parse("in-quad").unwrap().apply(t) - t * t).abs() < 1e-6);
            let out = 1.0 - (1.0 - t) * (1.0 - t);
            assert!((Ease::parse("out-quad").unwrap().apply(t) - out).abs() < 1e-6);
        }
    }

    #[test]
    fn overshooting_curves_leave_unit_range() {
        let back = Ease::parse("out-back").unwrap();
        assert!((0..100).any(|i| back.apply(i as f32 / 100.0) > 1.0));
        let elastic = Ease::parse("out-elastic").unwrap();
        assert!((0..100).any(|i| elastic.apply(i as f32 / 100.0) > 1.0));
    }

    #[test]
    fn cubic_bezier_matches_known_points() {
        // `ease`(0.25, 0.1, 0.25, 1)는 가운데에서 약 0.8024다(CSS 명세 값을 계산한 것).
        let ease = Ease::parse("cubic-bezier(0.25, 0.1, 0.25, 1)").unwrap();
        assert!((ease.apply(0.5) - 0.8024).abs() < 1e-3);
        let linear = Ease::parse("cubic-bezier(0, 0, 1, 1)").unwrap();
        assert!((linear.apply(0.3) - 0.3).abs() < 1e-4);
    }

    #[test]
    fn steps_jump_at_the_end_of_each_step() {
        let steps = Ease::parse("steps(4)").unwrap();
        assert_eq!(steps.apply(0.2), 0.0);
        assert_eq!(steps.apply(0.3), 0.25);
        assert_eq!(steps.apply(1.0), 1.0);
    }

    #[test]
    fn rejects_bad_names() {
        for name in [
            "",
            "in-",
            "out-wobble",
            "cubic-bezier(2, 0, 0, 1)",
            "steps(0)",
            "cubic-bezier(1,2)",
        ] {
            assert!(Ease::parse(name).is_err(), "{name}");
        }
    }
}
