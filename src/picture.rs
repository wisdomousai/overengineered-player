//! The film's picture: an H.264 stream (Annex B, Baseline, a keyframe every `keyint` frames)
//! that a thread downloads while it plays. Frames are decoded when they are needed; going back, or far ahead,
//! starts again from the keyframe before the frame.

use std::io::Read;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use anyhow::{Result, anyhow};
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;

#[derive(Default)]
struct Download {
    bytes: Vec<u8>,
    done: bool,
    error: Option<String>,
}

type Shared = Arc<(Mutex<Download>, Condvar)>;

pub struct Picture {
    shared: Shared,
    decoder: Decoder,
    /// Where the next NAL unit to decode starts.
    pos: usize,
    /// The number of the frame the decoder puts out next.
    next: usize,
    /// The frame now in `rgb`.
    current: Option<usize>,
    rgb: Vec<u8>,
    pub width: usize,
    pub height: usize,
    keyint: usize,
    /// Where each keyframe's NAL unit starts; keyframe k is frame k × keyint.
    keyframes: Vec<usize>,
    /// How far the stream has been searched for keyframes.
    scanned: usize,
    /// How many frames the stream has, once the decoder has reached its end.
    end: Option<usize>,
}

/// The start of the NAL unit after the one at `from` (both at a 00 00 01 start code), or None
/// when it isn't downloaded yet.
fn nal_end(bytes: &[u8], from: usize, done: bool) -> Option<usize> {
    let mut i = from + 3;
    while i + 3 <= bytes.len() {
        if bytes[i] == 0 && bytes[i + 1] == 0 && bytes[i + 2] == 1 {
            return Some(i);
        }
        i += 1;
    }
    done.then_some(bytes.len())
}

fn nal_start(bytes: &[u8], from: usize) -> Option<usize> {
    (from..bytes.len().saturating_sub(2))
        .find(|&i| bytes[i] == 0 && bytes[i + 1] == 0 && bytes[i + 2] == 1)
}

impl Picture {
    pub fn start(mut reader: Box<dyn Read + Send>, keyint: usize) -> Result<Self> {
        let shared: Shared = Arc::new((Mutex::new(Download::default()), Condvar::new()));
        let download = shared.clone();
        thread::spawn(move || {
            let (lock, ready) = &*download;
            let mut chunk = vec![0u8; 1 << 16];
            loop {
                let read = reader.read(&mut chunk);
                let mut d = lock.lock().unwrap();
                match read {
                    Ok(0) => d.done = true,
                    Ok(n) => d.bytes.extend_from_slice(&chunk[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        d.error = Some(e.to_string());
                        d.done = true;
                    }
                }
                let done = d.done;
                drop(d);
                ready.notify_all();
                if done {
                    break;
                }
            }
        });
        Ok(Picture {
            shared,
            decoder: Decoder::new()?,
            pos: 0,
            next: 0,
            current: None,
            rgb: Vec::new(),
            width: 0,
            height: 0,
            keyint,
            keyframes: Vec::new(),
            scanned: 0,
            end: None,
        })
    }

    /// Searches what has been downloaded for keyframes, up to keyframe `k`.
    fn scan(&mut self, k: usize) {
        let (lock, _) = &*self.shared;
        let d = lock.lock().unwrap();
        while self.keyframes.len() <= k {
            let Some(start) = nal_start(&d.bytes, self.scanned) else {
                break;
            };
            let Some(end) = nal_end(&d.bytes, start, d.done) else {
                break;
            };
            if d.bytes.get(start + 3).is_some_and(|b| b & 0x1f == 5) {
                // The first keyframe is decoded from the very start, with the stream's headers.
                self.keyframes
                    .push(if self.keyframes.is_empty() { 0 } else { start });
            }
            self.scanned = end;
        }
    }

    /// Why the download stopped, when it failed.
    pub fn error(&self) -> Option<String> {
        self.shared.0.lock().unwrap().error.clone()
    }

    /// How many frames the stream has, known once it has been decoded to the end.
    pub fn frames(&self) -> Option<usize> {
        self.end
    }

    /// The frame decoded last, as RGB rows of `width` pixels.
    pub fn rgb(&self) -> &[u8] {
        &self.rgb
    }

    /// Decodes frame `target`; false when the stream hasn't come that far yet. At the end of
    /// the stream the last frame stays.
    pub fn frame(&mut self, target: usize) -> Result<bool> {
        if self.current == Some(target) {
            return Ok(true);
        }
        if target < self.next || target >= self.next + 2 * self.keyint {
            let k = target / self.keyint;
            self.scan(k);
            if let Some(&offset) = self.keyframes.get(k) {
                self.pos = offset;
                self.next = k * self.keyint;
            } else if target < self.next {
                return Err(anyhow!("no keyframe before frame {target}"));
            }
        }
        while self.next <= target {
            let nal = {
                let (lock, _) = &*self.shared;
                let d = lock.lock().unwrap();
                let Some(start) = nal_start(&d.bytes, self.pos) else {
                    if d.done {
                        self.end = Some(self.next);
                    }
                    return Ok(d.done && self.current.is_some());
                };
                let Some(end) = nal_end(&d.bytes, start, d.done) else {
                    return Ok(false);
                };
                self.pos = end;
                d.bytes[start..end].to_vec()
            };
            if let Some(yuv) = self.decoder.decode(&nal)? {
                if self.next == target {
                    let (w, h) = yuv.dimensions();
                    self.width = w;
                    self.height = h;
                    self.rgb.resize(w * h * 3, 0);
                    yuv.write_rgb8(&mut self.rgb);
                    self.current = Some(target);
                }
                self.next += 1;
            }
        }
        Ok(self.current == Some(target))
    }
}
