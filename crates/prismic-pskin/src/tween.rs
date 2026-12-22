//! 목표가 바뀔 때마다 지금 값에서 새 목표까지 정해진 시간 동안 움직이는 전환(docs/skin-format.md 7.7절).

use crate::ease::Ease;
use crate::spring::MAX_STEP_SEC;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tween {
    /// 0보다 크다.
    pub duration_sec: f32,
    pub ease: Ease,
}

/// 진행 중인 전환 하나.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TweenRun {
    from: f32,
    target: f32,
    elapsed_sec: f32,
}

impl TweenRun {
    pub fn new(from: f32, target: f32) -> Self {
        Self {
            from,
            target,
            elapsed_sec: 0.0,
        }
    }
}

impl Tween {
    /// `run`을 `dt_sec`만큼 진행하고 `value`를 갱신한다. `target`이 바뀌었으면 지금 `value`에서 새로 출발한다.
    pub fn step(self, run: &mut TweenRun, value: &mut f32, target: f32, dt_sec: f32) {
        if !target.is_finite() {
            return;
        }
        if target != run.target {
            *run = TweenRun::new(*value, target);
        }
        let dt_sec = if dt_sec.is_finite() {
            dt_sec.clamp(0.0, MAX_STEP_SEC)
        } else {
            0.0
        };
        run.elapsed_sec = (run.elapsed_sec + dt_sec).min(self.duration_sec);
        // `step` 이징은 진행도 1에서도 앞 값을 돌려주므로 끝은 따로 맞춘다.
        *value = if run.elapsed_sec >= self.duration_sec {
            run.target
        } else {
            let rate = self.ease.apply(run.elapsed_sec / self.duration_sec);
            run.from + (run.target - run.from) * rate
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINEAR: Tween = Tween {
        duration_sec: 0.2,
        ease: Ease::Linear,
    };

    fn assert_close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-4, "{actual} != {expected}");
    }

    #[test]
    fn retargeting_starts_from_the_current_value() {
        let mut value = 0.0;
        let mut run = TweenRun::new(0.0, 0.0);
        LINEAR.step(&mut run, &mut value, 100.0, 0.1);
        assert_close(value, 50.0);
        LINEAR.step(&mut run, &mut value, 0.0, 0.05);
        assert_close(value, 37.5);
        LINEAR.step(&mut run, &mut value, 0.0, 0.1);
        LINEAR.step(&mut run, &mut value, 0.0, 0.1);
        assert_eq!(value, 0.0);
    }

    #[test]
    fn every_ease_ends_on_the_target() {
        for ease in [Ease::Step, Ease::Steps(3), Ease::OutElasticHalf] {
            let tween = Tween {
                duration_sec: 0.05,
                ease,
            };
            let mut value = 1.0;
            let mut run = TweenRun::new(1.0, 1.0);
            tween.step(&mut run, &mut value, 3.0, 0.1);
            assert_eq!(value, 3.0, "{ease:?}");
        }
    }
}
