//! Fenêtre dessinée par le processeur, sans OpenGL ni Direct3D : Windows Server, machines
//! virtuelles, bureau à distance. Là, l'un est absent et l'autre émule une carte graphique
//! (plus de 40 ms par image). Ici l'écran est découpé en tuiles, et seules celles dont le contenu
//! change sont redessinées et envoyées (GDI) : une frappe ne coûte que sa ligne.
//!
//! `Raster` transforme les triangles d'egui en pixels ; `run` est la fenêtre (winit).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage, TextureFilter, TextureId, ViewportCommand, ViewportId};
use eframe::epaint::{ClippedPrimitive, ImageData, ImageDelta, Primitive, textures::TexturesDelta};
use egui_winit::{ActionRequested, accesskit_winit, winit};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};

const TW: usize = 64;
const TH: usize = 32;
/// Fond avant le premier panneau (celui d'eframe).
const CLEAR: u32 = 0x000c0c0c;
/// Au plus ~60 images par seconde : pas de synchronisation verticale ici pour freiner.
const FRAME: Duration = Duration::from_millis(16);

struct Tex {
    w: usize,
    h: usize,
    px: Vec<Color32>,
    nearest: bool,
    /// Change quand un texte déjà affiché peut changer d'aspect.
    version: u64,
}

impl Tex {
    fn at(&self, x: isize, y: isize) -> [u8; 4] {
        let (x, y) = (x.clamp(0, self.w as isize - 1) as usize, y.clamp(0, self.h as isize - 1) as usize);
        self.px[y * self.w + x].to_array()
    }

    /// `u`, `v` en texels.
    fn sample(&self, u: f32, v: f32) -> [u8; 4] {
        if self.nearest {
            return self.at(u.floor() as isize, v.floor() as isize);
        }
        let (u, v) = (u - 0.5, v - 0.5);
        let (x, y) = (u.floor(), v.floor());
        let (fx, fy) = (((u - x) * 256.0) as u32, ((v - y) * 256.0) as u32);
        let (x, y) = (x as isize, y as isize);
        if fx == 0 && fy == 0 {
            return self.at(x, y);
        }
        let (a, b, c, d) = (self.at(x, y), self.at(x + 1, y), self.at(x, y + 1), self.at(x + 1, y + 1));
        std::array::from_fn(|i| {
            let top = a[i] as u32 * (256 - fx) + b[i] as u32 * fx;
            let bottom = c[i] as u32 * (256 - fx) + d[i] as u32 * fx;
            ((top * (256 - fy) + bottom * fy + 0x8000) >> 16) as u8
        })
    }
}

/// Un triangle, ou un rectangle aligné aux axes d'une seule couleur (`p[0]`, `p[1]` : coins).
struct Item {
    quad: bool,
    p: [[f32; 2]; 3],
    /// En texels.
    uv: [[f32; 2]; 3],
    c: [Color32; 3],
    /// Pixels : x0, y0, x1, y1.
    clip: [i32; 4],
    tex: usize,
}

fn mix(h: u64, v: u64) -> u64 {
    (h.rotate_left(5) ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

/// Premier pixel dont le centre est à droite de `v` (ou dessus).
fn px(v: f32) -> i32 {
    (v - 0.5).ceil() as i32
}

fn mul(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    std::array::from_fn(|i| ((a[i] as u32 * b[i] as u32 + 127) / 255) as u8)
}

/// Couleur prémultipliée par-dessus `dst`, comme le fait egui : sans passer en lumière linéaire.
#[inline]
fn blend(dst: &mut u32, [r, g, b, a]: [u8; 4]) {
    let src = (r as u32) << 16 | (g as u32) << 8 | b as u32;
    if a == 255 {
        *dst = src;
    } else if src != 0 || a != 0 {
        let k = 255 - a as u32;
        let scale = |v: u32| {
            let v = v * k + 0x0080_0080;
            (v + ((v >> 8) & 0x00ff_00ff)) >> 8 & 0x00ff_00ff
        };
        let (rb, g0) = (scale(*dst & 0x00ff_00ff), scale(*dst >> 8 & 0xff));
        if r.max(g).max(b) <= a {
            *dst = (rb | g0 << 8) + src;
        } else {
            // Couleur « additive » : peut dépasser 255.
            let ch = |v: u32, s: u8| (v + s as u32).min(255);
            *dst = ch(rb >> 16, r) << 16 | ch(g0, g) << 8 | ch(rb & 0xff, b);
        }
    }
}

fn span(row: &mut [u32], c: [u8; 4]) {
    if c[3] == 255 {
        row.fill((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32);
    } else if c != [0; 4] {
        row.iter_mut().for_each(|p| blend(p, c));
    }
}

/// Deux triangles qui forment un rectangle d'une couleur : lettres, fonds, traits.
fn as_quad(a: &Item, b: &Item) -> Option<Item> {
    if a.c != [a.c[0]; 3] || b.c != a.c {
        return None;
    }
    let all = || a.p.iter().zip(&a.uv).chain(b.p.iter().zip(&b.uv));
    let (mut lo, mut hi) = (a.p[0], a.p[0]);
    for (p, _) in all() {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    if lo[0] == hi[0] || lo[1] == hi[1] {
        return None;
    }
    let corner = |p: &[f32; 2]| -> Option<usize> {
        let i = |k: usize| if p[k] == lo[k] { Some(0) } else if p[k] == hi[k] { Some(1) } else { None };
        Some(i(0)? + 2 * i(1)?)
    };
    let mut uv: [Option<[f32; 2]>; 4] = [None; 4];
    let mut seen = [0u8; 2];
    for (k, (p, t)) in all().enumerate() {
        let c = corner(p)?;
        seen[k / 3] |= 1 << c;
        if *uv[c].get_or_insert(*t) != *t {
            return None;
        }
    }
    // Trois coins chacun, et le coin qui manque à l'un est opposé à celui qui manque à l'autre.
    let missing = |s: u8| (s.count_ones() == 3).then(|| (!s & 15).trailing_zeros());
    if missing(seen[0])? + missing(seen[1])? != 3 {
        return None;
    }
    let [a0, b0, c0, d0] = [uv[0]?, uv[1]?, uv[2]?, uv[3]?];
    if a0[0] != c0[0] || b0[0] != d0[0] || a0[1] != b0[1] || c0[1] != d0[1] {
        return None;
    }
    Some(Item { quad: true, p: [lo, hi, hi], uv: [a0, d0, d0], ..*a })
}

impl Item {
    fn bounds(&self) -> [i32; 4] {
        let n = if self.quad { 2 } else { 3 };
        let f = |k: usize| self.p[..n].iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[k]), b.max(p[k])));
        let ((x0, x1), (y0, y1)) = (f(0), f(1));
        [px(x0).max(self.clip[0]), px(y0).max(self.clip[1]), px(x1).min(self.clip[2]), px(y1).min(self.clip[3])]
    }

    fn hash(&self, version: u64) -> u64 {
        let mut h = mix(self.quad as u64 + 1, version);
        for i in 0..3 {
            let two = |v: [f32; 2]| (v[0].to_bits() as u64) << 32 | v[1].to_bits() as u64;
            h = mix(mix(mix(h, two(self.p[i])), two(self.uv[i])), u32::from_le_bytes(self.c[i].to_array()) as u64);
        }
        let c = self.clip;
        mix(mix(h, (c[0] as u64) << 32 | c[1] as u32 as u64), (c[2] as u64) << 32 | c[3] as u32 as u64)
    }

    /// Dessine la partie qui tombe dans `[x0, y0, x1, y1]` ; `band` commence à la ligne `top`.
    fn draw(&self, tex: &Tex, band: &mut [u32], width: usize, top: i32, area: [i32; 4]) {
        let b = self.bounds();
        let (x0, y0, x1, y1) = (b[0].max(area[0]), b[1].max(area[1]), b[2].min(area[2]), b[3].min(area[3]));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let row = |y: i32, l: i32, r: i32| {
            let s = (y - top) as usize * width;
            s + l as usize..s + r as usize
        };
        let flat_uv = self.uv[1] == self.uv[0] && self.uv[2] == self.uv[0];
        let flat_c = self.c == [self.c[0]; 3];
        let c0 = self.c[0].to_array();
        let solid = (flat_uv && flat_c).then(|| mul(tex.sample(self.uv[0][0], self.uv[0][1]), c0));
        if self.quad {
            if let Some(c) = solid {
                for y in y0..y1 {
                    span(&mut band[row(y, x0, x1)], c);
                }
                return;
            }
            let grad = |k: usize| (self.uv[1][k] - self.uv[0][k]) / (self.p[1][k] - self.p[0][k]);
            let (du, dv) = (grad(0), grad(1));
            let u0 = self.uv[0][0] + (x0 as f32 + 0.5 - self.p[0][0]) * du;
            // Lettre à sa taille exacte, posée sur les pixels : les texels se lisent tels quels.
            let exact = |g: f32, at: f32| (g - 1.0).abs() < 1e-3 && (at - at.floor() - 0.5).abs() < 0.02;
            for y in y0..y1 {
                let v = self.uv[0][1] + (y as f32 + 0.5 - self.p[0][1]) * dv;
                let out = &mut band[row(y, x0, x1)];
                let (tx, ty) = (u0.floor() as isize, v.floor() as isize);
                if exact(du, u0) && exact(dv, v) && tx >= 0 && ty >= 0 && tx as usize + out.len() <= tex.w && (ty as usize) < tex.h {
                    let s = ty as usize * tex.w + tx as usize;
                    for (p, t) in out.iter_mut().zip(&tex.px[s..]) {
                        match t.to_array() {
                            [0, 0, 0, 0] => {}
                            [255, 255, 255, 255] => blend(p, c0),
                            t => blend(p, mul(t, c0)),
                        }
                    }
                } else {
                    for (i, p) in out.iter_mut().enumerate() {
                        blend(p, mul(tex.sample(u0 + i as f32 * du, v), c0));
                    }
                }
            }
            return;
        }
        // Triangle. Une arête partagée est calculée dans le même sens des deux côtés : ni trou
        // ni pixel dessiné deux fois.
        let [p0, p1, p2] = self.p;
        let area2 = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p2[0] - p0[0]) * (p1[1] - p0[1]);
        if area2 == 0.0 {
            return;
        }
        // Variation d'une grandeur par pixel, en x et en y.
        let plane = |v: [f32; 3]| {
            let (d1, d2) = (v[1] - v[0], v[2] - v[0]);
            [v[0], (d1 * (p2[1] - p0[1]) - d2 * (p1[1] - p0[1])) / area2, (d2 * (p1[0] - p0[0]) - d1 * (p2[0] - p0[0])) / area2]
        };
        let col: [[f32; 3]; 4] = std::array::from_fn(|k| plane(self.c.map(|c| c.to_array()[k] as f32)));
        let uv: [[f32; 3]; 2] = std::array::from_fn(|k| plane(self.uv.map(|t| t[k])));
        let texel = flat_uv.then(|| tex.sample(self.uv[0][0], self.uv[0][1]));
        let edges = [(p0, p1), (p1, p2), (p2, p0)].map(|(a, b)| if (a[1], a[0]) <= (b[1], b[0]) { (a, b) } else { (b, a) });
        for y in y0..y1 {
            let yc = y as f32 + 0.5;
            let (mut l, mut r) = (f32::MAX, f32::MIN);
            for (a, b) in edges {
                if a[1] <= yc && yc < b[1] {
                    let x = a[0] + (yc - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                    (l, r) = (l.min(x), r.max(x));
                }
            }
            if l > r {
                continue;
            }
            let (l, r) = (px(l).max(x0), px(r).min(x1));
            if l >= r {
                continue;
            }
            let out = &mut band[row(y, l, r)];
            if let Some(c) = solid {
                span(out, c);
                continue;
            }
            let at = |q: &[f32; 3], x: f32| q[0] + q[1] * (x - p0[0]) + q[2] * (yc - p0[1]);
            for (i, p) in out.iter_mut().enumerate() {
                let x = (l + i as i32) as f32 + 0.5;
                let c: [u8; 4] = if flat_c { c0 } else { std::array::from_fn(|k| (at(&col[k], x) + 0.5) as u8) };
                blend(p, mul(texel.unwrap_or_else(|| tex.sample(at(&uv[0], x), at(&uv[1], x))), c));
            }
        }
    }
}

/// Une zone à envoyer à l'écran : x, y, largeur, hauteur.
pub type Damage = [u32; 4];

#[derive(Default)]
pub struct Raster {
    tex: HashMap<TextureId, Tex>,
    versions: u64,
    size: (usize, usize),
    /// Ce que contient chaque tuile à l'écran.
    tiles: Vec<u64>,
    bins: Vec<Vec<u32>>,
}

impl Raster {
    /// Prochaine image entièrement redessinée.
    pub fn forget(&mut self) {
        self.tiles.clear();
    }

    fn set(&mut self, id: TextureId, d: &ImageDelta) {
        let ImageData::Color(img) = &d.image;
        let [w, h] = img.resolution();
        match (d.pos, self.tex.get_mut(&id)) {
            (Some([x, y]), Some(t)) if x + w <= t.w && y + h <= t.h => {
                for (i, line) in img.pixels().chunks_exact(w).enumerate() {
                    let s = (y + i) * t.w + x;
                    t.px[s..s + w].copy_from_slice(line);
                }
                // Le texte ne fait qu'ajouter des lettres dans les places libres ; une image, non.
                if id != TextureId::default() {
                    self.versions += 1;
                    t.version = self.versions;
                }
            }
            _ => {
                self.versions += 1;
                let nearest = d.options.magnification == TextureFilter::Nearest;
                self.tex.insert(id, Tex { w, h, px: img.pixels().to_vec(), nearest, version: self.versions });
            }
        }
    }

    /// Dessine l'image dans `out` (qui contient encore la précédente) et rend les zones changées.
    pub fn paint(&mut self, out: &mut [u32], (w, h): (usize, usize), ppp: f32, prims: &[ClippedPrimitive], delta: &TexturesDelta) -> Vec<Damage> {
        for (id, ds) in &delta.set {
            ds.iter().for_each(|d| self.set(*id, d));
        }
        let (nx, ny) = (w.div_ceil(TW), h.div_ceil(TH));
        if self.size != (w, h) || self.tiles.len() != nx * ny {
            self.size = (w, h);
            self.tiles = vec![0; nx * ny];
            self.bins = vec![vec![]; nx * ny];
        }
        self.bins.iter_mut().for_each(Vec::clear);

        let white = Tex { w: 1, h: 1, px: vec![Color32::WHITE], nearest: true, version: 0 };
        let mut texs: Vec<&Tex> = vec![&white];
        let mut items: Vec<Item> = vec![];
        for cp in prims {
            let r = |v: f32, max: usize| ((v * ppp).round() as i32).clamp(0, max as i32);
            let k = cp.clip_rect;
            let clip = [r(k.min.x, w), r(k.min.y, h), r(k.max.x, w), r(k.max.y, h)];
            if clip[0] >= clip[2] || clip[1] >= clip[3] {
                continue;
            }
            match &cp.primitive {
                Primitive::Mesh(m) => {
                    let Some(t) = self.tex.get(&m.texture_id) else { continue };
                    let tex = texs.len();
                    texs.push(t);
                    let (tw, th) = (t.w as f32, t.h as f32);
                    let tri = |i: &[u32]| {
                        let v = [i[0], i[1], i[2]].map(|i| m.vertices[i as usize]);
                        Item { quad: false, p: v.map(|v| [v.pos.x * ppp, v.pos.y * ppp]), uv: v.map(|v| [v.uv.x * tw, v.uv.y * th]), c: v.map(|v| v.color), clip, tex }
                    };
                    let mut it = m.indices.chunks_exact(3).map(tri);
                    let mut cur = it.next();
                    while let Some(a) = cur {
                        cur = it.next();
                        match cur.as_ref().and_then(|b| as_quad(&a, b)) {
                            Some(q) => {
                                items.push(q);
                                cur = it.next();
                            }
                            None => items.push(a),
                        }
                    }
                }
                Primitive::Clear(c) => {
                    let p = [[c.min.x * ppp, c.min.y * ppp], [c.max.x * ppp, c.max.y * ppp], [c.max.x * ppp, c.max.y * ppp]];
                    items.push(Item { quad: true, p, uv: [[0.5; 2]; 3], c: [Color32::BLACK; 3], clip, tex: 0 });
                }
                // Dessin OpenGL direct : l'application n'en fait pas.
                Primitive::Callback(_) => {}
            }
        }

        // Chaque élément dans les tuiles qu'il touche ; l'empreinte dit si la tuile a changé.
        let mut now = vec![1u64; nx * ny];
        for (k, it) in items.iter().enumerate() {
            let [x0, y0, x1, y1] = it.bounds();
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let hash = it.hash(texs[it.tex].version);
            for ty in y0 as usize / TH..=(y1 as usize - 1) / TH {
                for tx in x0 as usize / TW..=(x1 as usize - 1) / TW {
                    let t = ty * nx + tx;
                    now[t] = mix(now[t], hash);
                    self.bins[t].push(k as u32);
                }
            }
        }
        let dirty: Vec<bool> = now.iter().zip(&self.tiles).map(|(a, b)| a != b).collect();
        self.tiles = now;

        // Une bande de tuiles par tâche, sur plusieurs cœurs quand il y a beaucoup à redessiner.
        let bins = &self.bins;
        let band = |ty: usize, px: &mut [u32]| {
            for tx in (0..nx).filter(|tx| dirty[ty * nx + tx]) {
                let (x0, x1) = (tx * TW, ((tx + 1) * TW).min(w));
                px.chunks_exact_mut(w).for_each(|l| l[x0..x1].fill(CLEAR));
                let (top, rows) = ((ty * TH) as i32, px.len() / w);
                for &k in &bins[ty * nx + tx] {
                    let it = &items[k as usize];
                    it.draw(texs[it.tex], px, w, top, [x0 as i32, top, x1 as i32, top + rows as i32]);
                }
            }
        };
        let todo: Vec<(usize, &mut [u32])> = out[..w * h].chunks_mut(w * TH).enumerate().filter(|(ty, _)| dirty[ty * nx..(ty + 1) * nx].contains(&true)).collect();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(6);
        if cores > 1 && dirty.iter().filter(|d| **d).count() > 64 {
            let mut parts: Vec<Vec<_>> = (0..cores).map(|_| vec![]).collect();
            for (i, t) in todo.into_iter().enumerate() {
                parts[i % cores].push(t);
            }
            let band = &band;
            std::thread::scope(|s| {
                let mine = parts.pop();
                for p in parts {
                    s.spawn(move || p.into_iter().for_each(|(ty, px)| band(ty, px)));
                }
                mine.into_iter().flatten().for_each(|(ty, px)| band(ty, px));
            });
        } else {
            todo.into_iter().for_each(|(ty, px)| band(ty, px));
        }

        delta.free.iter().for_each(|id| {
            self.tex.remove(id);
        });

        // Tuiles voisines réunies en rectangles.
        let mut zones: Vec<Damage> = vec![];
        for ty in 0..ny {
            let mut tx = 0;
            while tx < nx {
                let start = tx;
                while tx < nx && dirty[ty * nx + tx] {
                    tx += 1;
                }
                if tx > start {
                    let (x, y) = (start * TW, ty * TH);
                    let (zw, zh) = ((tx * TW).min(w) - x, ((ty + 1) * TH).min(h) - y);
                    match zones.iter_mut().find(|z| z[0] == x as u32 && z[2] == zw as u32 && z[1] + z[3] == y as u32) {
                        Some(z) => z[3] += zh as u32,
                        None => zones.push([x as u32, y as u32, zw as u32, zh as u32]),
                    }
                }
                tx += 1;
            }
        }
        zones
    }
}

// ---------------------------------------------------------------- la fenêtre

enum User {
    Repaint { when: Instant, pass: u64 },
    Access(accesskit_winit::Event),
}

impl From<accesskit_winit::Event> for User {
    fn from(e: accesskit_winit::Event) -> Self {
        Self::Access(e)
    }
}

type Window = Arc<winit::window::Window>;

struct Live<A> {
    app: A,
    window: Window,
    state: egui_winit::State,
    surface: softbuffer::Surface<Window, Window>,
    raster: Raster,
    info: egui::ViewportInfo,
    actions: Vec<ActionRequested>,
    shown: bool,
}

struct Runner<A, C> {
    ctx: egui::Context,
    viewport: egui::ViewportBuilder,
    create: Option<C>,
    proxy: EventLoopProxy<User>,
    live: Option<Live<A>>,
    /// Prochaine image à dessiner.
    next: Option<Instant>,
    last: Instant,
    /// On a demandé ce dessin ; sinon c'est Windows, qui veut toute la fenêtre.
    asked: bool,
    /// Fenêtre affichée, redimensionnée, découverte : tout envoyer, même si rien n'a changé.
    whole: bool,
    error: Option<String>,
}

/// Ouvre la fenêtre et fait tourner l'application jusqu'à sa fermeture.
pub fn run<A: FnMut(&mut egui::Ui)>(viewport: egui::ViewportBuilder, create: impl FnOnce(&egui::Context) -> A) -> Result<(), String> {
    let event_loop = EventLoop::<User>::with_user_event().build().map_err(|e| e.to_string())?;
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(2).unwrap());
    let (proxy, p) = (event_loop.create_proxy(), event_loop.create_proxy());
    ctx.set_request_repaint_callback(move |i| {
        if let Some(when) = Instant::now().checked_add(i.delay) {
            let _ = p.send_event(User::Repaint { when, pass: i.current_cumulative_pass_nr });
        }
    });
    let mut r = Runner { ctx, viewport, create: Some(create), proxy, live: None, next: None, last: Instant::now(), asked: false, whole: true, error: None };
    event_loop.run_app(&mut r).map_err(|e| e.to_string())?;
    r.error.map_or(Ok(()), Err)
}

impl<A: FnMut(&mut egui::Ui), C: FnOnce(&egui::Context) -> A> Runner<A, C> {
    fn open(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let Some(create) = self.create.take() else { return Ok(()) };
        // Cachée jusqu'à la première image : pas d'éclair blanc.
        let window = egui_winit::create_window(&self.ctx, el, &self.viewport.clone().with_visible(false)).map_err(|e| e.to_string())?;
        let window = Arc::new(window);
        let context = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
        let surface = softbuffer::Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
        let mut state = egui_winit::State::new(self.ctx.clone(), ViewportId::ROOT, &window, Some(window.scale_factor() as f32), window.theme(), Some(8192));
        state.init_accesskit(el, &window, self.proxy.clone());
        let mut info = egui::ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, &self.ctx, &window, true);
        let app = create(&self.ctx);
        // Chaque image compte, surtout à distance : pas de fondus.
        self.ctx.all_styles_mut(|s| s.animation_time = 0.0);
        self.live = Some(Live { app, window, state, surface, raster: Raster::default(), info, actions: vec![], shown: false });
        self.frame(el)
    }

    fn soon(&mut self, when: Instant) {
        let when = when.max(self.last + FRAME);
        self.next = Some(self.next.map_or(when, |n| n.min(when)));
    }

    fn frame(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let Some(v) = &mut self.live else { return Ok(()) };
        let all = !std::mem::take(&mut self.asked) | std::mem::take(&mut self.whole);
        self.last = Instant::now();
        egui_winit::update_viewport_info(&mut v.info, &self.ctx, &v.window, false);
        let mut input = v.state.take_egui_input(&v.window);
        let closing = v.info.close_requested();
        input.viewports = std::iter::once((ViewportId::ROOT, v.info.clone())).collect();
        v.info.events.clear();
        let out = self.ctx.run_ui(input, |ui| (v.app)(ui));
        v.state.handle_platform_output_with_event_loop(&v.window, el, out.platform_output);

        let size = v.window.inner_size();
        if let (Some(w), Some(h)) = (std::num::NonZeroU32::new(size.width), std::num::NonZeroU32::new(size.height)) {
            let dims = (size.width as usize, size.height as usize);
            let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
            v.surface.resize(w, h).map_err(|e| e.to_string())?;
            let mut buf = v.surface.buffer_mut().map_err(|e| e.to_string())?;
            if buf.age() != 1 {
                v.raster.forget();
            }
            let zones = v.raster.paint(&mut buf, dims, out.pixels_per_point, &prims, &out.textures_delta);
            if v.actions.iter().any(|a| matches!(a, ActionRequested::Screenshot(_))) {
                let px = buf.iter().map(|p| Color32::from_rgb((p >> 16) as u8, (p >> 8) as u8, *p as u8)).collect();
                let img = Arc::new(ColorImage::new([dims.0, dims.1], px));
                for a in &v.actions {
                    if let ActionRequested::Screenshot(cb) = a {
                        cb.clone().complete(img.clone());
                    }
                }
            }
            let rects: Vec<_> = zones
                .iter()
                .filter_map(|z| Some(softbuffer::Rect { x: z[0], y: z[1], width: std::num::NonZeroU32::new(z[2])?, height: std::num::NonZeroU32::new(z[3])? }))
                .collect();
            if all { buf.present() } else { buf.present_with_damage(&rects) }.map_err(|e| e.to_string())?;
        } else {
            // Réduite : rien à dessiner, mais les lettres nouvelles ne reviendront pas.
            for (id, ds) in &out.textures_delta.set {
                ds.iter().for_each(|d| v.raster.set(*id, d));
            }
        }
        for a in std::mem::take(&mut v.actions) {
            let e = match a {
                ActionRequested::Cut => egui::Event::Cut,
                ActionRequested::Copy => egui::Event::Copy,
                ActionRequested::Paste => match v.state.clipboard_text().map(|t| t.replace("\r\n", "\n")).filter(|t| !t.is_empty()) {
                    Some(t) => egui::Event::Paste(t),
                    None => continue,
                },
                _ => continue,
            };
            v.state.egui_input_mut().events.push(e);
            self.ctx.request_repaint();
        }
        if !v.shown {
            v.shown = true;
            v.window.set_visible(true);
            self.whole = true;
            self.ctx.request_repaint();
        }
        let commands = out.viewport_output.into_iter().find(|o| o.0 == ViewportId::ROOT).map(|o| o.1.commands).unwrap_or_default();
        if closing && !commands.contains(&ViewportCommand::CancelClose) {
            el.exit();
            return Ok(());
        }
        if !commands.is_empty() {
            egui_winit::process_viewport_commands(&self.ctx, &mut v.info, commands, &v.window, &mut v.actions);
            self.ctx.request_repaint();
        }
        Ok(())
    }

    fn check(&mut self, el: &ActiveEventLoop, r: Result<(), String>) {
        if let Err(e) = r {
            self.error = Some(e);
            el.exit();
        }
    }
}

impl<A: FnMut(&mut egui::Ui), C: FnOnce(&egui::Context) -> A> winit::application::ApplicationHandler<User> for Runner<A, C> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let r = self.open(el);
        self.check(el, r);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, e: User) {
        match e {
            User::Repaint { when, pass } => {
                // Demande d'avant la dernière image : déjà satisfaite.
                let now = self.ctx.cumulative_pass_nr();
                if now == pass || now == pass + 1 {
                    self.soon(when);
                }
            }
            User::Access(e) => {
                let Some(v) = &mut self.live else { return };
                match e.window_event {
                    accesskit_winit::WindowEvent::InitialTreeRequested => self.ctx.enable_accesskit(),
                    accesskit_winit::WindowEvent::ActionRequested(r) => v.state.on_accesskit_action_request(r),
                    accesskit_winit::WindowEvent::AccessibilityDeactivated => return self.ctx.disable_accesskit(),
                }
                self.soon(Instant::now());
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: winit::window::WindowId, e: WindowEvent) {
        let Some(v) = &mut self.live else { return };
        match e {
            WindowEvent::RedrawRequested => {
                let r = self.frame(el);
                return self.check(el, r);
            }
            WindowEvent::CloseRequested => {
                v.info.events.push(egui::ViewportEvent::Close);
                return self.soon(Instant::now());
            }
            _ => {}
        }
        self.whole |= matches!(e, WindowEvent::Resized(_) | WindowEvent::Focused(_) | WindowEvent::Occluded(_) | WindowEvent::ScaleFactorChanged { .. });
        if v.state.on_window_event(&v.window, &e).repaint {
            // Pendant un redimensionnement à la souris, Windows garde la main : dessiner tout de suite.
            if matches!(e, WindowEvent::Resized(_)) {
                v.window.request_redraw();
            }
            self.soon(Instant::now());
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(v) = &self.live else { return };
        match self.next {
            Some(n) if n <= Instant::now() => {
                self.next = None;
                self.asked = true;
                v.window.request_redraw();
                el.set_control_flow(ControlFlow::Wait);
            }
            Some(n) => el.set_control_flow(ControlFlow::WaitUntil(n)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, Rect, pos2, vec2};

    fn frame(ctx: &egui::Context, time: f64, events: Vec<egui::Event>, ui: impl FnMut(&mut egui::Ui)) -> (Vec<ClippedPrimitive>, TexturesDelta) {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 300.0))), time: Some(time), events, ..Default::default() };
        let out = ctx.run_ui(input, ui);
        (ctx.tessellate(out.shapes, out.pixels_per_point), out.textures_delta)
    }

    /// Les dessins partiels successifs donnent exactement l'image dessinée d'un coup.
    #[test]
    fn partial_redraw_matches_full_redraw() {
        let ctx = egui::Context::default();
        let size = (500, 300);
        let mut text = String::from("Bonjour\nligne 2");
        let (mut live, mut buf) = (Raster::default(), vec![0u32; size.0 * size.1]);
        let mut textures = TexturesDelta::default();
        for n in 0..12 {
            text.push(if n % 3 == 0 { '\n' } else { 'é' });
            let events = vec![egui::Event::PointerMoved(pos2(n as f32 * 30.0, 100.0))];
            let (prims, delta) = frame(&ctx, n as f64, events, |ui| {
                ui.label(&text);
                let _ = ui.button("Un bouton");
                ui.add(egui::ProgressBar::new(n as f32 / 12.0));
                ui.painter().circle_filled(pos2(300.0 + n as f32, 200.0), 25.0, Color32::from_rgba_unmultiplied(200, 80, 30, 120));
                ui.painter().add(egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(90) }.as_shape(Rect::from_min_size(pos2(350.0, 40.0), vec2(90.0, 50.0)), 6.0));
            });
            for (id, ds) in &delta.set {
                ds.iter().for_each(|d| textures.push(*id, d.clone()));
            }
            let zones = live.paint(&mut buf, size, 1.0, &prims, &delta);
            let (mut whole, mut other) = (vec![0u32; size.0 * size.1], Raster::default());
            other.paint(&mut whole, size, 1.0, &prims, &textures);
            assert!(buf == whole, "image {n}");
            if n == 5 {
                assert!(live.paint(&mut buf, size, 1.0, &prims, &TexturesDelta::default()).is_empty(), "rien n'a changé");
            }
            assert!(!zones.is_empty());
        }
    }

    #[test]
    fn shared_edges_have_no_gap_nor_overlap() {
        // Un éventail translucide : un trou ou un double passage changerait la couleur.
        let c = Color32::from_rgba_premultiplied(64, 64, 64, 128);
        let v = [pos2(50.3, 40.7), pos2(10.1, 5.9), pos2(95.2, 8.3), pos2(91.7, 88.8), pos2(7.4, 79.6)];
        let mut m = egui::Mesh::default();
        v.iter().for_each(|p| m.colored_vertex(*p, c));
        for k in 0..4 {
            m.add_triangle(0, 1 + k, 1 + (k + 1) % 4);
        }
        let mut r = Raster::default();
        let img = Arc::new(ColorImage::filled([1, 1], Color32::WHITE));
        let mut d = TexturesDelta::default();
        d.push(TextureId::default(), ImageDelta::full(img, Default::default()));
        let mut buf = vec![0u32; 100 * 100];
        let clip_rect = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        r.paint(&mut buf, (100, 100), 1.0, &[ClippedPrimitive { clip_rect, primitive: Primitive::Mesh(m) }], &d);
        let inside = buf[50 * 100 + 50];
        assert_ne!(inside, CLEAR);
        for y in 12..75 {
            for x in 14..88 {
                assert_eq!(buf[y * 100 + x], inside, "{x},{y}");
            }
        }
    }
}
