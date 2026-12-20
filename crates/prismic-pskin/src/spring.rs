//! 물리 애니메이션(docs/skin-format.md 7.7절). 프레임 사이 시간 `dt`로 닫힌 해를 써서 갱신하므로
//! 프레임레이트와 상관없이 같은 궤적을 따르고 `dt`가 커도 발산하지 않는다.

use std::f32::consts::PI;

/// 한 번에 진행하는 시간의 상한(초). 창 이동 등으로 멈췄다 돌아올 때 튀지 않게 한다.
pub const MAX_STEP_SEC: f32 = 0.1;

/// 감쇠비가 이보다 1에 가까우면 임계 감쇠 식을 쓴다. 감쇠 진동 식은 1 근처에서 0으로 나누게 된다.
const CRITICAL_EPSILON: f32 = 1e-4;

/// Apple SwiftUI `Spring(duration:bounce:)`과 같은 방식으로 정한 감쇠 조화 진동자(질량 1).
/// 강성 = (2π ÷ duration)², 감쇠비 = 1 − bounce. Apple 문서의 변환 예
/// (`Spring(duration: 0.5, bounce: 0.3)` = 강성 157.9, 감쇠 17.6)와 맞는다.
/// https://developer.apple.com/documentation/swiftui/spring
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    /// 고유 각진동수(rad/s).
    omega: f32,
    damping_ratio: f32,
}

impl Spring {
    /// `duration_sec`는 0보다 커야 하고 `bounce`는 0 이상 1 미만이다. 범위 밖이면 가장 가까운 값으로 자른다.
    pub fn new(duration_sec: f32, bounce: f32) -> Self {
        let duration_sec = if duration_sec.is_finite() {
            duration_sec.max(1e-3)
        } else {
            0.5
        };
        let bounce = if bounce.is_finite() {
            bounce.clamp(0.0, 0.99)
        } else {
            0.0
        };
        Self {
            omega: 2.0 * PI / duration_sec,
            damping_ratio: 1.0 - bounce,
        }
    }

    pub fn stiffness(self) -> f32 {
        self.omega * self.omega
    }

    pub fn damping(self) -> f32 {
        2.0 * self.damping_ratio * self.omega
    }

    /// `value`·`velocity`(초당)를 `target` 쪽으로 `dt_sec`만큼 진행한다. 목표가 바뀌어도 속도를 이어받는다.
    pub fn step(self, value: &mut f32, velocity: &mut f32, target: f32, dt_sec: f32) {
        let dt = if dt_sec.is_finite() {
            dt_sec.clamp(0.0, MAX_STEP_SEC)
        } else {
            0.0
        };
        if !target.is_finite() {
            return;
        }
        if !value.is_finite() || !velocity.is_finite() {
            *value = target;
            *velocity = 0.0;
            return;
        }
        let x0 = *value - target;
        let v0 = *velocity;
        let omega = self.omega;
        let zeta = self.damping_ratio;
        let (x, v) = if (1.0 - zeta).abs() < CRITICAL_EPSILON {
            let decay = (-omega * dt).exp();
            let b = v0 + omega * x0;
            ((x0 + b * dt) * decay, (v0 - omega * b * dt) * decay)
        } else {
            let omega_d = omega * (1.0 - zeta * zeta).sqrt();
            let decay = (-zeta * omega * dt).exp();
            let (sin, cos) = (omega_d * dt).sin_cos();
            let b = (v0 + zeta * omega * x0) / omega_d;
            let x = decay * (x0 * cos + b * sin);
            let v = decay * (v0 * cos - (zeta * omega * v0 + omega * omega * x0) / omega_d * sin);
            (x, v)
        };
        *value = target + x;
        *velocity = v;
    }
}

/// 넘치지 않는 지수 감쇠 따라가기. `half_life_sec`마다 목표까지 남은 거리가 절반이 된다.
pub fn follow(value: &mut f32, target: f32, half_life_sec: f32, dt_sec: f32) {
    if !target.is_finite() {
        return;
    }
    if !value.is_finite() || half_life_sec <= 0.0 || !half_life_sec.is_finite() {
        *value = target;
        return;
    }
    let dt = if dt_sec.is_finite() {
        dt_sec.clamp(0.0, MAX_STEP_SEC)
    } else {
        0.0
    };
    let remaining = 0.5f32.powf(dt / half_life_sec);
    *value = target + (*value - target) * remaining;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_apple_conversion_examples() {
        // Spring(duration: 0.5, bounce: 0.3) → 강성 157.9, 감쇠 17.6(Apple 문서).
        let spring = Spring::new(0.5, 0.3);
        assert!((spring.stiffness() - 157.9).abs() < 0.1);
        assert!((spring.damping() - 17.6).abs() < 0.1);
        // Spring(mass: 1, stiffness: 100, damping: 10) → duration 0.63, bounce 0.5.
        let spring = Spring::new(2.0 * PI / 10.0, 0.5);
        assert!((spring.stiffness() - 100.0).abs() < 0.01);
        assert!((spring.damping() - 10.0).abs() < 0.01);
    }

    fn simulate(spring: Spring, step_sec: f32, total_sec: f32) -> f32 {
        let (mut value, mut velocity) = (0.0, 0.0);
        let steps = (total_sec / step_sec).round() as usize;
        for _ in 0..steps {
            spring.step(&mut value, &mut velocity, 100.0, step_sec);
        }
        value
    }

    #[test]
    fn frame_rate_does_not_change_the_path() {
        for bounce in [0.0, 0.3, 0.7] {
            let spring = Spring::new(0.4, bounce);
            let at_60 = simulate(spring, 1.0 / 60.0, 0.25);
            let at_240 = simulate(spring, 1.0 / 240.0, 0.25);
            assert!(
                (at_60 - at_240).abs() < 1e-2,
                "bounce {bounce}: {at_60} {at_240}"
            );
        }
    }

    #[test]
    fn bounce_overshoots_and_zero_bounce_does_not() {
        let run = |bounce: f32| {
            let spring = Spring::new(0.4, bounce);
            let (mut value, mut velocity, mut peak) = (0.0f32, 0.0f32, 0.0f32);
            for _ in 0..240 {
                spring.step(&mut value, &mut velocity, 100.0, 1.0 / 120.0);
                peak = peak.max(value);
            }
            (peak, value)
        };
        let (peak, settled) = run(0.0);
        assert!(peak <= 100.0 + 1e-3);
        assert!((settled - 100.0).abs() < 0.1);
        let (peak, settled) = run(0.5);
        assert!(peak > 105.0);
        assert!((settled - 100.0).abs() < 0.5);
    }

    #[test]
    fn huge_steps_stay_finite() {
        let spring = Spring::new(0.05, 0.9);
        let (mut value, mut velocity) = (0.0, 1e6);
        for _ in 0..100 {
            spring.step(&mut value, &mut velocity, 1.0, 10.0);
            assert!(value.is_finite() && velocity.is_finite());
        }
    }

    #[test]
    fn follow_halves_the_distance_each_half_life() {
        let mut value = 0.0;
        follow(&mut value, 100.0, 0.08, 0.08);
        assert!((value - 50.0).abs() < 1e-3);
    }
}
