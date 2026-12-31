// VODKA Continued, 2026-12-28. Beer by Foxhound via larp-more-better v0.8.1.
// Adapted from crates/larp-gpu/src/rrraw for Native. See native/NOTICE.md.
// SPDX-License-Identifier: GPL-3.0-or-later
//! Decoding follows Normal's rrraw::hit::Camera, rr::View::from_raw
//! and dlss::forward_z. The trace constants store the negated eye.
type Matrix = [[f32; 4]; 4];

#[derive(Clone, Copy)]
pub(in crate::render) struct Camera {
    rotation: Matrix,
    inverse: Matrix,
    projection: Matrix,
    position: [f32; 3],
    jitter: [f32; 2],
}

impl Camera {
    pub fn decode(bytes: &[u8; 480]) -> Option<Self> {
        let word = |i: usize| f32::from_le_bytes(std::array::from_fn(|j| bytes[4 * i + j]));
        let matrix = |offset| -> Matrix {
            std::array::from_fn(|r| std::array::from_fn(|c| word(offset + 4 * r + c)))
        };
        let rotation = matrix(0);
        let mut projection = matrix(16);
        let inverse = matrix(32);
        let position = [48, 49, 50].map(|i| -word(i));
        let valid = (0..3).all(|r| {
            rotation[r][3] == 0.0
                && inverse[r][3] == 0.0
                && (0..3).all(|c| {
                    let dot = (0..3).map(|i| rotation[r][i] * rotation[c][i]).sum::<f32>();
                    (dot - f32::from(u8::from(r == c))).abs() < 1e-3
                        && (rotation[r][c] - inverse[c][r]).abs() < 1e-4
                })
        });
        if !valid
            || rotation[3] != [0.0, 0.0, 0.0, 1.0]
            || rotation[3] != inverse[3]
            || !position
                .iter()
                .chain(projection.iter().flatten())
                .all(|v| v.is_finite())
            || projection[0][0] <= 0.0
            || projection[1][1] <= 0.0
            || projection[2][3] != -1.0
            || projection[3][3] != 0.0
            || projection[3][2] <= 0.0
        {
            return None;
        }
        let jitter = [projection[2][0], projection[2][1]];
        projection[2][..2].fill(0.0);
        Some(Self {
            rotation,
            inverse,
            projection,
            position,
            jitter,
        })
    }

    pub fn pixels(&self, [w, h]: [u32; 2]) -> [f32; 2] {
        [
            self.jitter[0] * w as f32 * -0.5,
            self.jitter[1] * h as f32 * 0.5,
        ]
    }

    pub fn matches(&self, size: [u32; 2], jitter: [f32; 2]) -> bool {
        self.pixels(size)
            .into_iter()
            .zip(jitter)
            .all(|(a, b)| (a - b).abs() < 0.015)
    }

    pub fn words(&self) -> [u32; 12] {
        let p = [
            self.projection[0][0],
            self.projection[1][1],
            self.projection[3][2],
        ];
        std::array::from_fn(|i| {
            if i % 4 == 3 {
                p[i / 4]
            } else {
                self.inverse[i / 4][i % 4]
            }
        })
        .map(f32::to_bits)
    }

    pub fn depth_bias(&self) -> u32 {
        self.projection[2][2].to_bits()
    }

    pub fn matrices(&self) -> Option<[Matrix; 2]> {
        let mut view = self.rotation;
        for j in 0..3 {
            view[3][j] = -(0..3)
                .map(|i| f64::from(self.position[i]) * f64::from(view[i][j]))
                .sum::<f64>() as f32;
        }
        for row in &mut view {
            row[2] = -row[2];
        }
        let mut clip = self.projection;
        clip[2] = clip[2].map(|v| -v);
        view[3]
            .iter()
            .all(|v| v.is_finite())
            .then_some([view, clip])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> [u8; 480] {
        let mut words = [0f32; 120];
        for i in [0, 5, 10, 15, 32, 37, 42, 47] {
            words[i] = 1.0;
        }
        words[16] = 0.75;
        words[21] = 1.5;
        words[24] = -0.0005;
        words[25] = -0.001;
        words[27] = -1.0;
        words[30] = 0.2;
        words[48..51].copy_from_slice(&[-2.0, 3.0, -4.0]);
        std::array::from_fn(|i| words[i / 4].to_le_bytes()[i % 4])
    }

    #[test]
    fn eye_and_jitter_come_from_the_trace_and_matrices_are_forward_z() {
        let camera = Camera::decode(&camera()).unwrap();
        assert!(camera.matches([1000, 500], [0.25, -0.25]));
        assert!(!camera.matches([1000, 500], [0.25, -0.22]));
        assert!(!camera.matches([1000, 500], [f32::NAN, -0.25]));
        let [view, clip] = camera.matrices().unwrap();
        assert_eq!(view[3], [-2.0, 3.0, 4.0, 1.0]);
        assert_eq!(clip[2], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(camera.words()[11], 0.2f32.to_bits());
    }

    #[test]
    fn invalid_camera_never_supplies_hit_distance() {
        for (index, value) in [
            (0, 0f32),
            (32, 0.9),
            (27, 1.0),
            (30, 0.0),
            (48, f32::NAN),
            (24, f32::INFINITY),
        ] {
            let mut bytes = camera();
            bytes[4 * index..4 * index + 4].copy_from_slice(&value.to_le_bytes());
            assert!(Camera::decode(&bytes).is_none());
        }
    }
}
