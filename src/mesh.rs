//! 3D models (STL, OBJ) and a small software renderer for them.
use eframe::egui::{Color32, ColorImage};
type V = [f32; 3];

pub struct Mesh { pub tris: Vec<[V; 3]>, pub min: V, pub max: V }

fn sub(a: V, b: V) -> V { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn cross(a: V, b: V) -> V { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn dot(a: V, b: V) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }

impl Mesh {
    fn new(mut tris: Vec<[V; 3]>) -> Result<Self, String> {
        tris.retain(|t| t.iter().flatten().all(|c| c.is_finite()));
        if tris.is_empty() { return Err("the model has no faces".into()) }
        let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in tris.iter().flatten() { for i in 0..3 { min[i] = min[i].min(v[i]); max[i] = max[i].max(v[i]) } }
        Ok(Self { tris, min, max })
    }
    /// Half the diagonal, and the middle.
    pub fn frame(&self) -> (f32, V) { let s = self.size(); ((dot(s, s).sqrt() / 2.0).max(1e-9), std::array::from_fn(|i| (self.min[i] + self.max[i]) / 2.0)) }
    pub fn size(&self) -> V { sub(self.max, self.min) }
    /// Enclosed volume; only meaningful for closed models.
    pub fn volume(&self) -> f64 {
        self.tris.iter().map(|t| { let [a, b, c] = t.map(|v| sub(v, self.min)); dot(a, cross(b, c)) as f64 / 6.0 }).sum::<f64>().abs()
    }
    pub fn area(&self) -> f64 {
        self.tris.iter().map(|t| { let n = cross(sub(t[1], t[0]), sub(t[2], t[0])); dot(n, n).sqrt() as f64 / 2.0 }).sum()
    }
}

pub fn stl(b: &[u8]) -> Result<Mesh, String> {
    let count = b.get(80..84).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as usize);
    // Some binary files also start with "solid", so the size decides.
    if let Some(n) = count && n > 0 && (b.len() == 84 + n * 50 || !b.starts_with(b"solid")) {
        return Mesh::new(b[84..].chunks_exact(50).take(n).map(|t| {
            let f = |i: usize| f32::from_le_bytes(t[12 + i * 4..16 + i * 4].try_into().unwrap());
            [[f(0), f(1), f(2)], [f(3), f(4), f(5)], [f(6), f(7), f(8)]]
        }).collect());
    }
    let text = String::from_utf8_lossy(b);
    let v: Vec<V> = text.lines().filter_map(|l| l.trim().strip_prefix("vertex")).filter_map(three).collect();
    Mesh::new(v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
}
fn three(s: &str) -> Option<V> {
    let mut i = s.split_whitespace().map(|x| x.parse::<f32>());
    Some([i.next()?.ok()?, i.next()?.ok()?, i.next()?.ok()?])
}
pub fn obj(b: &[u8]) -> Result<Mesh, String> {
    let text = String::from_utf8_lossy(b);
    let (mut vs, mut tris) = (vec![], vec![]);
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("v ") { vs.push(three(r).unwrap_or_default()) }
        else if let Some(r) = l.strip_prefix("f ") {
            let ix: Vec<V> = r.split_whitespace().filter_map(|p| {
                let i: i64 = p.split('/').next()?.parse().ok()?;
                vs.get(if i < 0 { vs.len() as i64 + i } else { i - 1 } as usize).copied()
            }).collect();
            for i in 2..ix.len() { tris.push([ix[0], ix[i - 1], ix[i]]) }
        }
    }
    Mesh::new(tris)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Camera { pub yaw: f32, pub pitch: f32, pub zoom: f32, pub pan: [f32; 2] }
impl Default for Camera { fn default() -> Self { Self { yaw: 0.6, pitch: 0.45, zoom: 1.0, pan: [0.0; 2] } } }

/// Draws the model with Z up. Transparent where there is nothing. `gpu::Model` does the same on
/// the graphics card; this is for models that do not fit there.
pub fn render(m: &Mesh, w: usize, h: usize, cam: Camera) -> ColorImage {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let (radius, mid) = m.frame();
    let scale = w.min(h) as f32 * 0.47 * cam.zoom;
    let ((sy, cy), (sp, cp)) = (cam.yaw.sin_cos(), cam.pitch.sin_cos());
    // Result: x and y in pixels, z growing towards the viewer.
    let project = |v: V| -> V {
        let p = sub(v, mid).map(|c| c / radius);
        let (x, y) = (p[0] * cy + p[1] * sy, -p[0] * sy + p[1] * cy);
        [w as f32 / 2.0 + (x + cam.pan[0]) * scale, h as f32 / 2.0 - (p[2] * cp + y * sp - cam.pan[1]) * scale, p[2] * sp - y * cp]
    };
    let mut screen = vec![[[0f32; 3]; 3]; m.tris.len()];
    let part = m.tris.len().div_ceil(threads);
    crate::task::scope(|sc| for (src, dst) in m.tris.chunks(part).zip(screen.chunks_mut(part)) {
        sc.spawn(move || for (t, o) in src.iter().zip(dst) { *o = t.map(project) });
    });
    let mut pixels = vec![Color32::TRANSPARENT; w * h];
    let band = h.div_ceil(threads);
    let screen = &screen;
    crate::task::scope(|sc| for (bi, px) in pixels.chunks_mut(band * w).enumerate() {
        sc.spawn(move || {
            let (top, rows) = (bi * band, px.len() / w);
            let mut depth = vec![f32::MIN; px.len()];
            for t in screen {
                let [a, b, c] = *t;
                let y0 = a[1].min(b[1]).min(c[1]).max(top as f32).ceil() as usize;
                let y1 = a[1].max(b[1]).max(c[1]).min((top + rows) as f32 - 1.0);
                let x0 = a[0].min(b[0]).min(c[0]).max(0.0).ceil() as usize;
                let x1 = a[0].max(b[0]).max(c[0]).min(w as f32 - 1.0);
                if y1 < y0 as f32 || x1 < x0 as f32 { continue }
                let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                if area.abs() < 1e-9 { continue }
                let k = scale;
                let n = cross([(b[0] - a[0]) / k, (a[1] - b[1]) / k, b[2] - a[2]], [(c[0] - a[0]) / k, (a[1] - c[1]) / k, c[2] - a[2]]);
                let len = dot(n, n).sqrt().max(1e-20);
                let n = n.map(|v| v / len * if n[2] < 0.0 { -1.0 } else { 1.0 });
                let light = 0.22 + 0.5 * dot(n, [-0.35, 0.55, 0.76]).max(0.0) + 0.3 * n[2];
                let col = Color32::from_rgb((light * 178.0) as u8, (light * 205.0) as u8, (light * 212.0) as u8);
                for y in y0..=y1 as usize {
                    for x in x0..=x1 as usize {
                        let (fx, fy) = (x as f32, y as f32);
                        let u = ((b[0] - fx) * (c[1] - fy) - (b[1] - fy) * (c[0] - fx)) / area;
                        let v = ((c[0] - fx) * (a[1] - fy) - (c[1] - fy) * (a[0] - fx)) / area;
                        let q = 1.0 - u - v;
                        if u < 0.0 || v < 0.0 || q < 0.0 { continue }
                        let z = a[2] * u + b[2] * v + c[2] * q;
                        let i = (y - top) * w + x;
                        if z > depth[i] { depth[i] = z; px[i] = col }
                    }
                }
            }
        });
    });
    ColorImage::new([w, h], pixels)
}
