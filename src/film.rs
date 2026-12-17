//! The film's shot list (film.json) and what goes over the picture as characters: balloons with
//! their lines typed in, subtitles, rain, speed lines, steam and notes. The timing and geometry
//! follow the site's browser player (src/play/film/player.ts in the portfolio).

use serde::Deserialize;
use serde_json::Value;

use crate::screen::Grid;

const PAGE_W: f64 = 1024.0;
const PAGE_H: f64 = 1536.0;
const INSET: f64 = 6.0;
pub const ASPECT: f64 = 16.0 / 9.0;
const TYPE_PER_SECOND: f64 = 30.0;
const FADE: f64 = 0.5;
const JACK: f64 = 0.9;
const PAPER: [u8; 3] = [248, 246, 240];
const INK: [u8; 3] = [18, 18, 18];
/// The browser player's grid, which particle speeds and sizes were tuned for.
const ART_COLS: f64 = 320.0;
const ART_ROWS: f64 = 180.0;

/// Left, top, right and bottom, as fractions of the page.
type Rect = [f64; 4];

#[derive(Deserialize)]
struct Page {
    panels: Vec<Rect>,
    balloons: Vec<Rect>,
}

#[derive(Deserialize)]
struct Shot {
    page: usize,
    panel: usize,
    cam: [f64; 6],
    #[serde(default)]
    lines: Vec<(usize, String)>,
    sec: Option<f64>,
    #[serde(default)]
    fx: Vec<Value>,
    into: Option<String>,
}

#[derive(Deserialize)]
pub struct Film {
    pub title: String,
    pub fps: f64,
    /// Frames from one keyframe of the picture stream to the next.
    pub keyint: usize,
    /// The comic's pages and the shots taken from them, for the lines typed into balloons and
    /// the effects over the picture. A film without shots plays its picture alone.
    #[serde(default)]
    pages: Vec<Page>,
    #[serde(default)]
    shots: Vec<Shot>,
}

struct Line {
    balloon: usize,
    text: String,
    start: f64,
}

pub struct Timed {
    pub start: f64,
    pub end: f64,
    lines: Vec<Line>,
}

enum Fx {
    Rain,
    Speed,
    Shake,
    Rise { steam: bool, x: f64, y: f64 },
    Other,
}

fn fx(v: &Value) -> Fx {
    match v {
        Value::String(s) => match s.as_str() {
            "rain" => Fx::Rain,
            "speed" => Fx::Speed,
            "shake" => Fx::Shake,
            _ => Fx::Other,
        },
        Value::Array(a) => Fx::Rise {
            steam: a.first().and_then(Value::as_str) == Some("steam"),
            x: a.get(1).and_then(Value::as_f64).unwrap_or(0.5),
            y: a.get(2).and_then(Value::as_f64).unwrap_or(0.5),
        },
        _ => Fx::Other,
    }
}

#[derive(Clone, Copy)]
struct Window {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// The panel's size and the part of it the camera sees.
struct View {
    pw: f64,
    ph: f64,
    win: Window,
}

impl View {
    /// Where a point of the panel (0–1) is in a grid of gc × gr.
    fn on_screen(&self, px: f64, py: f64, gc: f64, gr: f64) -> (f64, f64) {
        (
            (px * self.pw - self.win.x) / self.win.w * gc,
            (py * self.ph - self.win.y) / self.win.h * gr,
        )
    }
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}

fn ease(p: f64) -> f64 {
    if p < 0.5 {
        2.0 * p * p
    } else {
        1.0 - (-2.0 * p + 2.0).powi(2) / 2.0
    }
}

/// A steady random number for a cell and a moment.
fn hash(a: f64, b: f64, c: f64) -> f64 {
    let s = (a * 127.1 + b * 311.7 + c * 74.7).sin() * 43758.5453;
    s - s.floor()
}

/// The panel's picture area, in page pixels.
fn inner(b: &Rect) -> Window {
    Window {
        x: b[0] * PAGE_W + INSET,
        y: b[1] * PAGE_H + INSET,
        w: (b[2] - b[0]) * PAGE_W - 2.0 * INSET,
        h: (b[3] - b[1]) * PAGE_H - 2.0 * INSET,
    }
}

/// What the camera sees of a panel (pw × ph): zoom 0 shows all of it, 1 fills the frame.
fn camera_window(pw: f64, ph: f64, cx: f64, cy: f64, zoom: f64) -> Window {
    let contain = pw.max(ph * ASPECT);
    let cover = pw.min(ph * ASPECT);
    let w = contain * (cover / contain).powf(zoom);
    let h = w / ASPECT;
    let place = |centre: f64, size: f64, span: f64| {
        if size <= span {
            clamp(centre * span - size / 2.0, 0.0, span - size)
        } else {
            (span - size) / 2.0
        }
    };
    Window {
        x: place(cx, w, pw),
        y: place(cy, h, ph),
        w,
        h,
    }
}

/// Words broken into lines no wider than `width`, or None when a word doesn't fit.
fn wrap(text: &str, width: usize) -> Option<Vec<String>> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let n = word.chars().count();
        if n > width {
            return None;
        }
        if line.is_empty() {
            line = word.to_string();
        } else if line.chars().count() + 1 + n <= width {
            line.push(' ');
            line.push_str(word);
        } else {
            lines.push(std::mem::replace(&mut line, word.to_string()));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    Some(lines)
}

impl Film {
    pub fn timeline(&self) -> Vec<Timed> {
        let mut at = 0.0;
        self.shots
            .iter()
            .map(|shot| {
                let mut t = match shot.into.as_deref() {
                    Some("fade") => FADE + 0.2,
                    Some("jack") => JACK,
                    _ => 0.45,
                };
                let lines = shot
                    .lines
                    .iter()
                    .map(|(balloon, text)| {
                        let start = t;
                        let n = text.chars().count() as f64;
                        t = start + n / TYPE_PER_SECOND + 0.7 + n * 0.045;
                        Line {
                            balloon: *balloon,
                            text: text.clone(),
                            start,
                        }
                    })
                    .collect();
                let length = shot.sec.unwrap_or(3.2).max(t + 0.5);
                let timed = Timed {
                    start: at,
                    end: at + length,
                    lines,
                };
                at += length;
                timed
            })
            .collect()
    }

    fn view(&self, s: &Timed, index: usize, local: f64) -> View {
        let shot = &self.shots[index];
        let b = inner(&self.pages[shot.page].panels[shot.panel]);
        let p = ease(clamp(local / (s.end - s.start), 0.0, 1.0));
        let [x0, y0, z0, x1, y1, z1] = shot.cam;
        let mut win = camera_window(
            b.w,
            b.h,
            x0 + (x1 - x0) * p,
            y0 + (y1 - y0) * p,
            z0 + (z1 - z0) * p,
        );
        if shot.fx.iter().any(|f| matches!(fx(f), Fx::Shake)) {
            let k = win.w * 0.025 * (-local * 2.2).exp();
            win.x += k * ((local * 53.0).sin() + (local * 31.7).sin()) * 0.5;
            win.y += k * ((local * 47.3).sin() + (local * 23.1).sin()) * 0.5;
        }
        View {
            pw: b.w,
            ph: b.h,
            win,
        }
    }

    /// Draws what goes over the picture of shot `index`, `local` seconds into it.
    pub fn draw(&self, shots: &[Timed], index: usize, local: f64, grid: &mut Grid) {
        let view = self.view(&shots[index], index, local);
        self.particles(index, local, &view, grid);
        self.lettering(&shots[index], index, local, &view, grid);
    }

    fn particles(&self, index: usize, local: f64, view: &View, grid: &mut Grid) {
        let gc = grid.w as f64;
        let gr = grid.h as f64;
        let sx = gc / ART_COLS;
        let sy = gr / ART_ROWS;
        for f in &self.shots[index].fx {
            match fx(f) {
                Fx::Rain => {
                    let drops = (gc * gr / 55.0).floor() as usize;
                    for k in 0..drops {
                        let k = k as f64;
                        let speed = (38.0 + 30.0 * hash(k, 1.0, 0.0)) * sy;
                        let y = (local * speed + hash(k, 2.0, 0.0) * (gr + 8.0)) % (gr + 8.0) - 4.0;
                        let x = hash(k, 3.0, 0.0) * (gc + gr * 0.3) - y * 0.3;
                        let b = 120.0 + 90.0 * hash(k, 4.0, 0.0);
                        let (c, r) = (x.round() as i64, y.round() as i64);
                        grid.glyph(c, r, '/', [b * 0.8, b * 0.9, b], 220.0 / 255.0);
                        grid.glyph(
                            (x + 0.3).round() as i64,
                            r - 1,
                            '/',
                            [b * 0.5, b * 0.6, b * 0.7],
                            150.0 / 255.0,
                        );
                    }
                }
                Fx::Speed => {
                    for k in 0..16 {
                        let k = k as f64;
                        let r = (hash(k, 5.0, 0.0) * gr).floor() as i64;
                        let len = ((6.0 + (hash(k, 6.0, 0.0) * 18.0).floor()) * sx).max(2.0) as i64;
                        let travel = local * (70.0 + 60.0 * hash(k, 7.0, 0.0)) * sx
                            + hash(k, 8.0, 0.0) * gc * 2.0;
                        let x = gc - travel % (gc * 1.6);
                        for j in 0..len {
                            let a = (200.0 - j as f64 * 8.0 / sx).max(0.0) / 255.0;
                            let ch = if j < 2 { '=' } else { '-' };
                            grid.glyph(
                                (x + j as f64).round() as i64,
                                r,
                                ch,
                                [255.0, 240.0, 210.0],
                                a,
                            );
                        }
                    }
                }
                Fx::Rise { steam, x, y } => {
                    let (ex, ey) = view.on_screen(x, y, gc, gr);
                    let n = if steam { 14 } else { 6 };
                    for k in 0..n {
                        let age =
                            (local * if steam { 0.45 } else { 0.3 } + k as f64 / n as f64) % 1.0;
                        let rise = age * gr * if steam { 0.22 } else { 0.3 };
                        let sway = (age * 7.0 + k as f64 * 1.9).sin()
                            * if steam { 2.5 } else { 4.0 }
                            * (0.3 + age)
                            * sx.max(0.5);
                        let ch = if steam {
                            ['~', ')', '(', '~', '.'][((age * 5.0) as usize).min(4)]
                        } else {
                            ['♪', '♫'][k % 2]
                        };
                        let a = (230.0 * (age * std::f64::consts::PI).sin()) / 255.0;
                        let colour = if steam {
                            [235.0, 230.0, 220.0]
                        } else {
                            [255.0, 220.0, 140.0]
                        };
                        let drift = if steam { 0.0 } else { age * 6.0 * sx.max(0.5) };
                        grid.glyph(
                            (ex + sway + drift).round() as i64,
                            (ey - rise).round() as i64,
                            ch,
                            colour,
                            a,
                        );
                    }
                }
                Fx::Shake | Fx::Other => {}
            }
        }
    }

    /// The balloons in the shot's panel, and the lines typed into them as they're said.
    fn lettering(&self, s: &Timed, index: usize, local: f64, view: &View, grid: &mut Grid) {
        let shot = &self.shots[index];
        let page = &self.pages[shot.page];
        let b = inner(&page.panels[shot.panel]);
        let gc = grid.w as f64;
        let gr = grid.h as f64;
        let mut subtitle: Option<String> = None;
        for (i, bal) in page.balloons.iter().enumerate() {
            let cx = (bal[0] + bal[2]) / 2.0 * PAGE_W;
            let cy = (bal[1] + bal[3]) / 2.0 * PAGE_H;
            if cx < b.x || cx > b.x + b.w || cy < b.y || cy > b.y + b.h {
                continue;
            }
            let (left, top) = view.on_screen(
                (bal[0] * PAGE_W - b.x) / b.w,
                (bal[1] * PAGE_H - b.y) / b.h,
                gc,
                gr,
            );
            let (right, bottom) = view.on_screen(
                (bal[2] * PAGE_W - b.x) / b.w,
                (bal[3] * PAGE_H - b.y) / b.h,
                gc,
                gr,
            );
            let ex = (left + right) / 2.0;
            let ey = (top + bottom) / 2.0;
            // A little over the balloon's box and squarer than an ellipse, so none of its erased
            // white shows round the edge.
            let rx = (right - left) / 2.0 + 1.0;
            let ry = (bottom - top) / 2.0 + 1.0;
            for r in (ey - ry).floor() as i64..=(ey + ry).ceil() as i64 {
                for c in (ex - rx).floor() as i64..=(ex + rx).ceil() as i64 {
                    let dx = ((c as f64 + 0.5 - ex) / rx).abs().powi(3);
                    let dy = ((r as f64 + 0.5 - ey) / ry).abs().powi(3);
                    if dx + dy <= 1.0 {
                        grid.letter(c, r, ' ', INK, PAPER);
                    }
                }
            }
            let Some(line) = s.lines.iter().find(|l| l.balloon == i) else {
                continue;
            };
            if local < line.start {
                continue;
            }
            let shown = ((local - line.start) * TYPE_PER_SECOND).floor() as usize;
            // The rectangle inside the balloon, cut to the frame when it is partly off it.
            let x0 = (ex - rx * 0.8).max(1.0);
            let x1 = (ex + rx * 0.8).min(gc - 1.0);
            let y0 = (ey - ry * 0.72).max(1.0);
            let y1 = (ey + ry * 0.72).min(gr - 1.0);
            let room = (y1 - y0).floor() as usize + 1;
            let fits = if x1 - x0 >= 3.0 {
                wrap(&line.text, (x1 - x0).floor() as usize)
            } else {
                None
            };
            let Some(fits) = fits.filter(|f| f.len() <= room) else {
                subtitle = Some(line.text.chars().take(shown).collect());
                continue;
            };
            let mx = (x0 + x1) / 2.0;
            let my = (y0 + y1) / 2.0;
            let gap = if 2 * fits.len() - 1 <= room { 2.0 } else { 1.0 };
            let mut remaining = shown;
            for (k, text) in fits.iter().enumerate() {
                let r = (my - (gap * (fits.len() as f64 - 1.0) + 1.0) / 2.0 + gap * k as f64)
                    .round() as i64;
                let n = text.chars().count();
                let c0 = (mx - n as f64 / 2.0).round() as i64;
                for (j, ch) in text.chars().enumerate().take(remaining) {
                    grid.letter(c0 + j as i64, r, ch, INK, PAPER);
                }
                remaining = remaining.saturating_sub(n + 1);
            }
        }
        if let Some(sub) = subtitle {
            let width = (gc * 0.6).floor() as usize;
            let lines = wrap(if sub.is_empty() { " " } else { &sub }, width)
                .unwrap_or_else(|| vec![sub.clone()]);
            for (k, text) in lines.iter().enumerate() {
                let r = grid.h as i64 - 2 - lines.len() as i64 + k as i64;
                let n = text.chars().count() as i64;
                let c0 = (gc / 2.0 - n as f64 / 2.0).round() as i64;
                let chars: Vec<char> = text.chars().collect();
                for j in -1..=n {
                    let ch = if j >= 0 && j < n {
                        chars[j as usize]
                    } else {
                        ' '
                    };
                    grid.letter(c0 + j, r, ch, INK, PAPER);
                }
            }
        }
    }
}
