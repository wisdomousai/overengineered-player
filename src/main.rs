//! Plays a film in the terminal as coloured characters: Sandbox Blues, episode 1, from
//! overengineered.ch unless another source is given.

mod film;
mod picture;
mod screen;

use std::io::{self, Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::{cursor, execute, terminal};

use film::{ASPECT, Film};
use picture::Picture;
use screen::{Grid, Screen};

const SOURCE: &str = "https://overengineered.ch/film/sandbox-blues-1/terminal/";

const HELP: &str = "\
usage: overengineered-player [source]

Plays the film at source, a folder or web address holding film.json and picture.h264
(default: https://overengineered.ch/film/sandbox-blues-1/terminal/).

keys: space pauses, left and right go to the previous and next shot (10 seconds back or
forward in a film without shots), q quits.";

/// Seconds the arrow keys move in a film without shots.
const SKIP: f64 = 10.0;

fn open(source: &str, name: &str) -> Result<Box<dyn Read + Send>> {
    if source.starts_with("http://") || source.starts_with("https://") {
        let url = format!("{}/{}", source.trim_end_matches('/'), name);
        let response = ureq::get(&url).call().with_context(|| url.clone())?;
        Ok(Box::new(response.into_body().into_reader()))
    } else {
        let path = Path::new(source).join(name);
        Ok(Box::new(
            std::fs::File::open(&path).with_context(|| path.display().to_string())?,
        ))
    }
}

/// Puts the terminal back as it was, also when the player panics.
struct Terminal;

impl Terminal {
    fn enter() -> Result<Self> {
        terminal::enable_raw_mode()?;
        let mut out = io::stdout();
        execute!(out, terminal::EnterAlternateScreen, cursor::Hide)?;
        // No line wrap, so a character in the last column never scrolls the screen.
        out.write_all(b"\x1b[?7l")?;
        out.flush()?;
        Ok(Terminal)
    }

    fn leave() {
        let mut out = io::stdout();
        let _ = out.write_all(b"\x1b[0m\x1b[?7h");
        let _ = execute!(out, cursor::Show, terminal::LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        Terminal::leave();
    }
}

/// The picture's size in cells and where it sits, centred at 16:9 on the terminal's cells.
struct Layout {
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
}

fn layout() -> Result<Layout> {
    let (cols, rows) = terminal::size()?;
    // How much taller than wide a cell is, when the terminal says; about 2 in most fonts.
    let cell = terminal::window_size()
        .ok()
        .filter(|s| s.width > 0 && s.height > 0)
        .map(|s| (s.height as f64 / rows as f64) / (s.width as f64 / cols as f64))
        .unwrap_or(2.0);
    let (cols, rows) = (cols as f64, rows as f64);
    let mut w = cols;
    let mut h = (w / ASPECT / cell).round();
    if h > rows {
        h = rows;
        w = (h * ASPECT * cell).round().min(cols);
    }
    let (w, h) = (w.max(1.0) as usize, h.max(1.0) as usize);
    Ok(Layout {
        w,
        h,
        x0: (cols as usize - w) / 2,
        y0: (rows as usize - h) / 2,
    })
}

fn main() -> Result<()> {
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        Some("-h" | "--help") => {
            println!("{HELP}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("overengineered-player {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let source = arg.unwrap_or_else(|| SOURCE.to_string());
    // ring builds with a plain C compiler on every platform; the film is public, so the
    // post-quantum key exchange rustls deprecates it for doesn't matter here.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let film: Film = serde_json::from_reader(open(&source, "film.json")?).context("film.json")?;
    let shots = film.timeline();
    // A film without shots plays until its picture stream ends.
    let total = shots.last().map_or(f64::INFINITY, |s| s.end);
    let fps = film.fps;
    let mut picture = Picture::start(open(&source, "picture.h264")?, film.keyint)?;

    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        Terminal::leave();
        hook(info);
    }));
    let terminal = Terminal::enter()?;
    let truecolor =
        std::env::var("COLORTERM").is_ok_and(|v| v.contains("truecolor") || v.contains("24bit"));
    let mut screen = Screen::new(truecolor);
    let mut out = io::stdout().lock();
    let mut place = layout()?;
    let mut grid = Grid::new(place.w, place.h);
    screen.reset(&mut out)?;

    let tick = Duration::from_secs_f64(1.0 / fps);
    let mut clock = 0.0f64;
    let mut paused = false;
    let mut waiting = true;
    let mut last = Instant::now();
    let shot_at = |t: f64| {
        shots
            .iter()
            .position(|s| t < s.end)
            .or(shots.len().checked_sub(1))
    };

    loop {
        let began = Instant::now();
        while event::poll(Duration::ZERO)? {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        return Ok(());
                    }
                    KeyCode::Char(' ') => paused = !paused,
                    KeyCode::Right => {
                        clock = match shot_at(clock) {
                            Some(i) => shots.get(i + 1).map_or(total, |s| s.start),
                            None => clock + SKIP,
                        };
                    }
                    KeyCode::Left => {
                        clock = match shot_at(clock) {
                            Some(i) if clock - shots[i].start > 1.0 || i == 0 => shots[i].start,
                            Some(i) => shots[i - 1].start,
                            None => (clock - SKIP).max(0.0),
                        };
                    }
                    _ => {}
                },
                Event::Resize(..) => {
                    place = layout()?;
                    grid = Grid::new(place.w, place.h);
                    screen.reset(&mut out)?;
                }
                _ => {}
            }
        }
        let now = Instant::now();
        if !paused && !waiting {
            clock += (now - last).as_secs_f64().min(0.1);
        }
        last = now;
        if clock >= total {
            return Ok(());
        }

        let frame = (clock * fps) as usize;
        if picture.frames().is_some_and(|n| frame >= n) {
            return Ok(());
        }
        match picture.frame(frame)? {
            true => {
                waiting = false;
                grid.paint(picture.rgb(), picture.width, picture.height);
                if let Some(i) = shot_at(clock) {
                    film.draw(&shots, i, clock - shots[i].start, &mut grid);
                }
                if paused {
                    let c = grid.w as i64;
                    grid.glyph(c - 4, 1, '▌', [200.0; 3], 1.0);
                    grid.glyph(c - 3, 1, '▌', [200.0; 3], 1.0);
                }
                screen.draw(&grid, place.x0, place.y0, &mut out)?;
            }
            false => {
                if let Some(error) = picture.error() {
                    drop(terminal);
                    anyhow::bail!("the film stopped downloading: {error}");
                }
                waiting = true;
                if frame == 0 {
                    grid.clear();
                    grid.centre(&film.title, [150, 150, 150]);
                    screen.draw(&grid, place.x0, place.y0, &mut out)?;
                }
            }
        }

        let spent = began.elapsed();
        if spent < tick {
            event::poll(tick - spent)?;
        }
    }
}
