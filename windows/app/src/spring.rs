//! 용수철 움직임(맥 노치처럼 살짝 튕기며 멈춤). 시간 간격이 들쭉날쭉해도 같은 모양이 되게 작은 걸음으로 나눠 계산한다.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    stiffness: f32,
    damping: f32,
}

impl Spring {
    /// `response`: 한 번 출렁이는 데 걸리는 시간(초), `damping`: 1이면 튕기지 않음.
    pub fn new(value: f32, response: f32, damping: f32) -> Spring {
        let omega = std::f32::consts::TAU / response.max(0.01);
        Spring { value, velocity: 0.0, target: value, stiffness: omega * omega, damping: 2.0 * damping * omega }
    }

    /// 바로 그 값으로(동작 줄이기, 처음 표시).
    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 0.05 && self.velocity.abs() < 0.05
    }

    /// `seconds`만큼 움직인다. 아직 움직이는 중이면 true. 멈추면 목표 값에 딱 맞춘다.
    pub fn step(&mut self, seconds: f32) -> bool {
        if !self.is_settled() {
            let mut left = seconds.clamp(0.0, 0.1);
            while left > 0.0 {
                let dt = left.min(1.0 / 240.0);
                let force = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
                self.velocity += force * dt;
                self.value += self.velocity * dt;
                left -= dt;
            }
        }
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Spring;

    #[test]
    fn settles_on_target() {
        let mut spring = Spring::new(0.0, 0.4, 0.8);
        spring.target = 100.0;
        let mut frames = 0;
        while spring.step(1.0 / 60.0) {
            frames += 1;
            assert!(frames < 600, "멈추지 않음");
        }
        assert!((spring.value - 100.0).abs() < 0.01);
        assert!(frames > 10, "너무 빨리 멈춤: {frames}");
    }
}
