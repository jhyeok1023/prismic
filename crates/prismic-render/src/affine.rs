/// 2×3 아핀 변환. 점 `(x, y)`를 `x_axis * x + y_axis * y + origin`으로 옮긴다. 좌표는 px이고 y는 아래로다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine {
    pub x_axis: [f32; 2],
    pub y_axis: [f32; 2],
    pub origin: [f32; 2],
}

impl Default for Affine {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine {
    pub const IDENTITY: Self = Self {
        x_axis: [1.0, 0.0],
        y_axis: [0.0, 1.0],
        origin: [0.0, 0.0],
    };

    pub fn translation(offset: [f32; 2]) -> Self {
        Self {
            origin: offset,
            ..Self::IDENTITY
        }
    }

    pub fn scale(x: f32, y: f32) -> Self {
        Self {
            x_axis: [x, 0.0],
            y_axis: [0.0, y],
            ..Self::IDENTITY
        }
    }

    /// 아래로 1px 갈 때마다 왼쪽으로 `x`px, 오른쪽으로 1px 갈 때마다 위로 `y`px 민다.
    pub fn shear(x: f32, y: f32) -> Self {
        Self {
            x_axis: [1.0, -y],
            y_axis: [-x, 1.0],
            ..Self::IDENTITY
        }
    }

    /// 화면에서 시계 방향으로 돌린다.
    pub fn rotation_deg(clockwise_deg: f32) -> Self {
        // sin·cos의 반올림 오차로 돌리지 않은 스프라이트의 좌표까지 어긋나지 않게 한다.
        if clockwise_deg == 0.0 {
            return Self::IDENTITY;
        }
        let (sin, cos) = clockwise_deg.to_radians().sin_cos();
        Self {
            x_axis: [cos, sin],
            y_axis: [-sin, cos],
            ..Self::IDENTITY
        }
    }

    /// 이 변환을 원점 대신 `pivot`을 중심으로 건다.
    pub fn around(self, pivot: [f32; 2]) -> Self {
        Self::translation([-pivot[0], -pivot[1]])
            .then(&self)
            .then(&Self::translation(pivot))
    }

    /// 이 변환을 먼저, `outer`를 나중에 건다.
    pub fn then(&self, outer: &Self) -> Self {
        Self {
            x_axis: outer.apply_vector(self.x_axis),
            y_axis: outer.apply_vector(self.y_axis),
            origin: outer.apply(self.origin),
        }
    }

    pub fn apply(&self, point: [f32; 2]) -> [f32; 2] {
        let [x, y] = self.apply_vector(point);
        [x + self.origin[0], y + self.origin[1]]
    }

    fn apply_vector(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            self.x_axis[0] * x + self.y_axis[0] * y,
            self.x_axis[1] * x + self.y_axis[1] * y,
        ]
    }

    /// 넓이가 0으로 눌려 되돌릴 수 없으면 `None`.
    pub fn inverse(&self) -> Option<Self> {
        let determinant = self.x_axis[0] * self.y_axis[1] - self.y_axis[0] * self.x_axis[1];
        let scale = 1.0 / determinant;
        if !scale.is_finite() {
            return None;
        }
        let linear = Self {
            x_axis: [self.y_axis[1] * scale, -self.x_axis[1] * scale],
            y_axis: [-self.y_axis[0] * scale, self.x_axis[0] * scale],
            origin: [0.0; 2],
        };
        let [x, y] = linear.apply_vector(self.origin);
        Some(Self {
            origin: [-x, -y],
            ..linear
        })
    }
}
