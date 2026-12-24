/// Draws the app icon: a hexagon with an eye. Shared with build.rs.
pub fn rgba(size: u32) -> Vec<u8> {
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    const N: u32 = 4;
    for y in 0..size {
        for x in 0..size {
            let (mut inside, mut white) = (0u32, 0u32);
            for i in 0..N * N {
                let u = ((x * N + i % N) as f32 + 0.5) / (size * N) as f32 * 2.0 - 1.0;
                let v = ((y * N + i / N) as f32 + 0.5) / (size * N) as f32 * 2.0 - 1.0;
                let (p, q) = (u.abs(), v.abs());
                if p < 0.84 && p * 0.5 + q * 0.866 < 0.84 {
                    inside += 1;
                    // The eye is where two circles overlap, minus the iris ring.
                    let r = (u * u + v * v).sqrt();
                    let lens = u * u + (q + 0.42).powi(2) < 0.72 * 0.72;
                    white += (lens && !(0.13..0.23).contains(&r)) as u32;
                }
            }
            let t = y as f32 / size as f32;
            let mix = |from: f32, to: f32| {
                let base = from + (to - from) * t;
                let f = if inside == 0 { 0.0 } else { white as f32 / inside as f32 };
                (base + (255.0 - base) * f) as u8
            };
            px.extend([mix(38.0, 14.0), mix(178.0, 112.0), mix(160.0, 118.0), (inside * 255 / (N * N)) as u8]);
        }
    }
    px
}
