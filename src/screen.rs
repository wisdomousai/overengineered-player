//! The character grid and how it reaches the terminal without flicker: each frame is one write
//! inside a synchronized update (DEC mode 2026, which terminals without it ignore), and only the
//! cells that changed since the last frame are sent.

use std::io::{self, Write};

const RAMP: &[char] = &[' ', '.', ':', '-', '=', '+', '*', '%', '#', '@'];
/// How dark the cell behind each character is, as in the browser player.
const BACKING: f32 = 0.3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: [u8; 3],
    pub bg: [u8; 3],
    /// A letter or particle: its character is always sent exactly, where a picture cell may
    /// stay one step off on the ramp.
    pub exact: bool,
}

const BLANK: Cell = Cell {
    ch: ' ',
    fg: [0; 3],
    bg: [0; 3],
    exact: false,
};

pub struct Grid {
    pub w: usize,
    pub h: usize,
    pub cells: Vec<Cell>,
}

impl Grid {
    pub fn new(w: usize, h: usize) -> Self {
        Grid {
            w,
            h,
            cells: vec![BLANK; w * h],
        }
    }

    fn at(&mut self, c: i64, r: i64) -> Option<&mut Cell> {
        if c < 0 || r < 0 || c >= self.w as i64 || r >= self.h as i64 {
            return None;
        }
        self.cells.get_mut(r as usize * self.w + c as usize)
    }

    /// A character over the picture, its colour mixed with what was there by `alpha`.
    pub fn glyph(&mut self, c: i64, r: i64, ch: char, fg: [f64; 3], alpha: f64) {
        let a = alpha.clamp(0.0, 1.0);
        if a < 0.08 {
            return;
        }
        if let Some(cell) = self.at(c, r) {
            cell.ch = ch;
            cell.exact = true;
            for k in 0..3 {
                cell.fg[k] = (cell.fg[k] as f64 * (1.0 - a) + fg[k].clamp(0.0, 255.0) * a) as u8;
            }
        }
    }

    /// A character on a background of its own, as in a balloon.
    pub fn letter(&mut self, c: i64, r: i64, ch: char, fg: [u8; 3], bg: [u8; 3]) {
        if let Some(cell) = self.at(c, r) {
            *cell = Cell {
                ch,
                fg,
                bg,
                exact: true,
            };
        }
    }

    pub fn clear(&mut self) {
        self.cells.fill(BLANK);
    }

    /// Text in the middle of the grid, for the title while the film loads.
    pub fn centre(&mut self, text: &str, fg: [u8; 3]) {
        let n = text.chars().count() as i64;
        let c0 = (self.w as i64 - n) / 2;
        let r = self.h as i64 / 2;
        for (j, ch) in text.chars().enumerate() {
            self.letter(c0 + j as i64, r, ch, fg, [0; 3]);
        }
    }

    /// The picture (pw × ph RGB) as characters: brightness picks the character, the picture's
    /// colour colours it, and a darker copy fills the cell behind it.
    pub fn paint(&mut self, rgb: &[u8], pw: usize, ph: usize) {
        for r in 0..self.h {
            let y0 = r * ph / self.h;
            let y1 = ((r + 1) * ph / self.h).max(y0 + 1).min(ph);
            for c in 0..self.w {
                let x0 = c * pw / self.w;
                let x1 = ((c + 1) * pw / self.w).max(x0 + 1).min(pw);
                let mut sum = [0u32; 3];
                for y in y0..y1 {
                    let row = &rgb[(y * pw + x0) * 3..(y * pw + x1) * 3];
                    for p in row.chunks_exact(3) {
                        sum[0] += p[0] as u32;
                        sum[1] += p[1] as u32;
                        sum[2] += p[2] as u32;
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as u32;
                let col = [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8];
                let lum =
                    (0.299 * col[0] as f32 + 0.587 * col[1] as f32 + 0.114 * col[2] as f32) / 255.0;
                let ch = RAMP[((lum * RAMP.len() as f32) as usize).min(RAMP.len() - 1)];
                // Colours are rounded so that small changes don't resend a cell every frame.
                let fg = col.map(|v| v & 0xf8);
                let bg = col.map(|v| (v as f32 * BACKING) as u8 & 0xf0);
                self.cells[r * self.w + c] = Cell {
                    ch,
                    fg,
                    bg,
                    exact: false,
                };
            }
        }
    }
}

/// Whether a cell on screen can stay for the new one: the same character or the next one on the
/// ramp (picture cells only), in nearly the same colours. Small shimmer in the picture then sends
/// nothing, and a slow fade is sent in steps once it has drifted far enough from what is shown.
fn close_enough(shown: Cell, new: Cell) -> bool {
    let ramp = |ch: char| RAMP.iter().position(|&r| r == ch);
    let same_char = shown.ch == new.ch
        || !(shown.exact || new.exact)
            && matches!((ramp(shown.ch), ramp(new.ch)), (Some(a), Some(b)) if a.abs_diff(b) <= 1);
    let near = |a: [u8; 3], b: [u8; 3], by: u8| (0..3).all(|k| a[k].abs_diff(b[k]) <= by);
    same_char && near(shown.fg, new.fg, 20) && near(shown.bg, new.bg, 16)
}

/// The nearest xterm colour, for terminals without 24-bit colour: from the 6×6×6 cube or the
/// grey ramp, whose finer dark steps keep this mostly dark film from going black.
fn xterm256(c: [u8; 3]) -> u8 {
    const LEVELS: [i32; 6] = [0, 95, 135, 175, 215, 255];
    let level = |v: u8| match v {
        0..48 => 0,
        48..115 => 1,
        _ => (v as usize - 35) / 40,
    };
    let cube = c.map(level);
    let grey = ((c.iter().map(|&v| v as i32).sum::<i32>() / 3 - 3) / 10).clamp(0, 23);
    let dist = |to: [i32; 3]| (0..3).map(|k| (c[k] as i32 - to[k]).pow(2)).sum::<i32>();
    if dist([8 + 10 * grey; 3]) < dist(cube.map(|l| LEVELS[l])) {
        232 + grey as u8
    } else {
        (16 + 36 * cube[0] + 6 * cube[1] + cube[2]) as u8
    }
}

pub struct Screen {
    prev: Vec<Cell>,
    out: Vec<u8>,
    truecolor: bool,
}

impl Screen {
    pub fn new(truecolor: bool) -> Self {
        Screen {
            prev: Vec::new(),
            out: Vec::with_capacity(1 << 20),
            truecolor,
        }
    }

    /// Forgets what is on screen, so the next frame is drawn whole; clears it first.
    pub fn reset(&mut self, w: &mut impl Write) -> io::Result<()> {
        self.prev.clear();
        w.write_all(b"\x1b[0m\x1b[2J")?;
        w.flush()
    }

    fn colour(&mut self, layer: u8, c: [u8; 3]) {
        if self.truecolor {
            let _ = write!(self.out, "{};2;{};{};{}", layer, c[0], c[1], c[2]);
        } else {
            let _ = write!(self.out, "{};5;{}", layer, xterm256(c));
        }
    }

    /// Sends the grid, placed at column x0 and row y0 of the terminal.
    pub fn draw(
        &mut self,
        grid: &Grid,
        x0: usize,
        y0: usize,
        w: &mut impl Write,
    ) -> io::Result<()> {
        let whole = self.prev.len() != grid.cells.len();
        if whole {
            self.prev.clear();
        }
        self.out.clear();
        self.out.extend_from_slice(b"\x1b[?2026h");
        let mut cursor: Option<(usize, usize)> = None;
        let mut fg: Option<[u8; 3]> = None;
        let mut bg: Option<[u8; 3]> = None;
        for r in 0..grid.h {
            for c in 0..grid.w {
                let i = r * grid.w + c;
                let cell = grid.cells[i];
                if whole {
                    self.prev.push(cell);
                } else if close_enough(self.prev[i], cell) {
                    continue;
                } else {
                    self.prev[i] = cell;
                }
                if cursor != Some((c, r)) {
                    let _ = write!(self.out, "\x1b[{};{}H", y0 + r + 1, x0 + c + 1);
                }
                let new_fg = fg != Some(cell.fg);
                let new_bg = bg != Some(cell.bg);
                if new_fg || new_bg {
                    self.out.extend_from_slice(b"\x1b[");
                    if new_fg {
                        self.colour(38, cell.fg);
                    }
                    if new_fg && new_bg {
                        self.out.push(b';');
                    }
                    if new_bg {
                        self.colour(48, cell.bg);
                    }
                    self.out.push(b'm');
                    fg = Some(cell.fg);
                    bg = Some(cell.bg);
                }
                let mut utf8 = [0u8; 4];
                self.out
                    .extend_from_slice(cell.ch.encode_utf8(&mut utf8).as_bytes());
                cursor = Some((c + 1, r));
            }
        }
        self.out.extend_from_slice(b"\x1b[?2026l");
        w.write_all(&self.out)?;
        w.flush()
    }
}
