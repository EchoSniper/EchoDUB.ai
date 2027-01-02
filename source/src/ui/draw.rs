use super::*;
use std::collections::HashMap;
use Act::*;
const BG: u32 = 0x11152b;
const STAGE: u32 = 0x090c1d;
const WHITE: u32 = 0xf6f6ff;
const MUTED: u32 = 0xb0badb;
const ACCENT: u32 = 0xafa2ff;
const BUTTON: u32 = 0x222944;
const HOVER: u32 = 0x343b66;
const ERROR: u32 = 0xffa8ba;
const DARK: u32 = 0x10102b;
const CENTER: u32 = DT_CENTER;
const LEFT: u32 = DT_LEFT;
fn rgb(v: u32) -> u32 {
    (v & 0xff00) | ((v & 255) << 16) | (v >> 16)
}
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
impl Default for Surface {
    fn default() -> Self {
        Self {
            dc: null_mut(),
            bmp: null_mut(),
            old: null_mut(),
            w: 0,
            h: 0,
            fonts: HashMap::new(),
        }
    }
}
pub struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
    fonts: HashMap<(i32, i32), HFONT>,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.is_null() {
                SelectObject(self.dc, self.old);
                DeleteObject(self.bmp);
                DeleteDC(self.dc);
            }
            for f in self.fonts.values() {
                DeleteObject(*f);
            }
        }
    }
}
impl Surface {
    unsafe fn prepare(&mut self, dc: HDC, w: i32, h: i32) -> bool {
        if self.w == w && self.h == h && !self.dc.is_null() {
            return true;
        }
        *self = Self::default();
        self.w = w;
        self.h = h;
        self.dc = CreateCompatibleDC(dc);
        self.bmp = CreateCompatibleBitmap(dc, w, h);
        if self.dc.is_null() || self.bmp.is_null() {
            *self = Self::default();
            return false;
        }
        self.old = SelectObject(self.dc, self.bmp);
        SetBkMode(self.dc, TRANSPARENT as i32);
        SetStretchBltMode(self.dc, COLORONCOLOR);
        true
    }
    fn fill(&self, r: RECT, c: u32, radius: i32) {
        unsafe {
            if r.right <= r.left || r.bottom <= r.top {
                return;
            }
            let b = CreateSolidBrush(rgb(c));
            if radius > 0 {
                let brush = SelectObject(self.dc, b);
                let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
                RoundRect(
                    self.dc,
                    r.left,
                    r.top,
                    r.right + 1,
                    r.bottom + 1,
                    radius * 2,
                    radius * 2,
                );
                SelectObject(self.dc, brush);
                SelectObject(self.dc, pen);
            } else {
                FillRect(self.dc, &r, b);
            }
            DeleteObject(b);
        }
    }
    fn label(&mut self, mut r: RECT, s: &str, size: i32, weight: i32, color: u32, align: u32) {
        unsafe {
            if r.right <= r.left || s.is_empty() {
                return;
            }
            let f = *self.fonts.entry((size, weight)).or_insert_with(|| {
                CreateFontW(
                    -size,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as _,
                    0,
                    0,
                    CLEARTYPE_QUALITY as _,
                    0,
                    wide("Segoe UI").as_ptr(),
                )
            });
            let old = SelectObject(self.dc, f);
            SetTextColor(self.dc, rgb(color));
            let flags = if align & DT_WORDBREAK != 0 {
                align | DT_END_ELLIPSIS | DT_NOPREFIX
            } else {
                align | DT_SINGLELINE | DT_END_ELLIPSIS | DT_VCENTER | DT_NOPREFIX
            };
            DrawTextW(self.dc, wide(s).as_ptr(), -1, &mut r, flags);
            SelectObject(self.dc, old);
        }
    }
    fn icon(&self, icon: HICON, x: i32, y: i32, size: i32) {
        unsafe {
            DrawIconEx(self.dc, x, y, icon, size, size, 0, null_mut(), DI_NORMAL);
        }
    }
    fn video(&self, r: RECT, data: &[u8], info: &media::Info) {
        unsafe {
            let mut b: BITMAPINFO = zeroed();
            let hdr = &mut b.bmiHeader;
            hdr.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            hdr.biWidth = info.width as i32;
            hdr.biHeight = -(info.height as i32);
            hdr.biPlanes = 1;
            hdr.biBitCount = 32;
            hdr.biCompression = BI_RGB;
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let scale = (w as f64 / info.width as f64).min(h as f64 / info.height as f64);
            let (dw, dh) = (
                (info.width as f64 * scale).round() as i32,
                (info.height as f64 * scale).round() as i32,
            );
            StretchDIBits(
                self.dc,
                r.left + (w - dw) / 2,
                r.top + (h - dh) / 2,
                dw,
                dh,
                0,
                0,
                info.width as i32,
                info.height as i32,
                data.as_ptr().cast(),
                &b,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
}
impl App {
    fn button(&mut self, r: RECT, a: Act, label: &str, selected: bool) {
        self.zones.push(Zone(r, a));
        let hot = self.hover == Some(a);
        let bg = match (selected, hot) {
            (true, true) => 0xc7bcff,
            (true, false) => ACCENT,
            (false, true) => HOVER,
            (false, false) => BUTTON,
        };
        self.surface.fill(r, bg, 8);
        let mut t = r;
        t.left += 6;
        t.right -= 6;
        self.surface.label(
            t,
            label,
            15,
            600,
            if selected { DARK } else { WHITE },
            CENTER,
        )
    }
    fn setting(&mut self, x: i32, y: i32, w: i32, title: &str, text: &str, a: Act) {
        self.surface
            .label(rect(x + 2, y, w, 18), title, 13, 500, MUTED, LEFT);
        let r = rect(x, y + 23, w, 39);
        self.zones.push(Zone(r, a));
        self.surface.fill(
            r,
            if self.hover == Some(a) && self.dub.is_none() {
                HOVER
            } else {
                BUTTON
            },
            7,
        );
        self.surface.label(
            rect(x + 12, y + 23, w - 38, 39),
            text,
            15,
            500,
            if self.dub.is_some() { MUTED } else { WHITE },
            LEFT,
        );
        self.surface.label(
            rect(x + w - 28, y + 22, 22, 39),
            "⌄",
            16,
            600,
            MUTED,
            CENTER,
        )
    }
    fn bar(&mut self, x: i32, y: i32, w: i32, f: f64, extra: f64, a: Act) {
        let v = (f.clamp(0., 1.) * w as f64) as i32;
        let width = ((f + extra).clamp(0., 1.) * w as f64) as i32;
        self.zones.push(Zone(rect(x, y - 9, w, 19), a));
        self.surface.fill(rect(x, y - 2, w, 5), 0x363f68, 2);
        if width > v {
            self.surface
                .fill(rect(x + v, y - 2, width - v, 5), 0x5067ce, 2)
        }
        self.surface.fill(rect(x, y - 2, v, 5), ACCENT, 2);
        let radius = if self.hover == Some(a) { 7 } else { 5 };
        self.surface.fill(
            rect(x + v - radius, y - radius, radius * 2, radius * 2),
            WHITE,
            radius,
        )
    }
    fn landing(&mut self, w: i32, top: i32, h: i32) {
        let cx = w / 2;
        let cy = top + h / 2;
        if self.loading.is_some() {
            self.surface.label(
                rect(0, cy - 20, w, 40),
                "Opening video…",
                22,
                600,
                WHITE,
                CENTER,
            );
            return;
        }
        // A small symmetric waveform around the app icon.
        let levels = [
            7, 14, 21, 10, 27, 40, 21, 12, 23, 39, 53, 31, 19, 11, 27, 46, 66, 43, 24, 10,
        ];
        for (i, &level) in levels.iter().enumerate() {
            for sign in [-1, 1] {
                let x = cx + sign * (52 + 8 * i as i32);
                self.surface.fill(
                    rect(x - 2, cy - 74 - level / 2, 4, level),
                    if i < 6 {
                        if sign < 0 {
                            0x68a4ff
                        } else {
                            0xb08bff
                        }
                    } else if i < 13 {
                        if sign < 0 {
                            0x395dab
                        } else {
                            0x654bb3
                        }
                    } else {
                        0x29305e
                    },
                    2,
                )
            }
        }
        self.surface.icon(self.icon, cx - 30, cy - 104, 60);
        self.surface.label(
            rect(0, cy - 32, w, 40),
            "Drop a video here",
            30,
            600,
            WHITE,
            CENTER,
        );
        self.surface.label(
            rect(0, cy + 12, w, 25),
            "Play a local file with voice-matched English dialogue.",
            16,
            400,
            MUTED,
            CENTER,
        );
        self.button(rect(cx - 80, cy + 50, 160, 41), Open, "Open video", true);
        self.surface.label(
            rect(cx - 186, cy + 101, 140, 28),
            "Try a sample",
            14,
            400,
            MUTED,
            DT_RIGHT,
        );
        for (x, a, name) in [(cx - 34, Japanese, "Japanese"), (cx + 55, Korean, "Korean")] {
            let r = rect(x, cy + 101, 83, 28);
            self.zones.push(Zone(r, a));
            self.surface.label(
                r,
                name,
                14,
                600,
                if self.hover == Some(a) { WHITE } else { ACCENT },
                CENTER,
            )
        }
    }
    fn draw(&mut self, w: i32, h: i32) {
        self.zones.clear();
        let hidden = self.hide();
        let full = self.full.is_some();
        let top = if full { 0 } else { 60 };
        let bottom = if hidden { h } else { h - 196 };
        let stage = rect(0, top, w, bottom - top);
        self.surface.fill(rect(0, 0, w, h), BG, 0);
        if !full {
            self.surface.icon(self.icon, 21, 15, 30);
            self.surface
                .label(rect(61, 0, 168, 59), "Echo's Dub Lab", 21, 700, WHITE, LEFT);
            if let Some(info) = &self.info {
                let file = info.path.file_name().unwrap_or_default().to_string_lossy();
                self.surface.fill(rect(226, 20, 1, 20), 0x394265, 0);
                self.surface.label(
                    rect(242, 0, (w - 935).max(0), 60),
                    &file,
                    15,
                    400,
                    MUTED,
                    LEFT,
                )
            }
            for k in 0..64 {
                let c = ((62 + 95 * k / 63) << 16) | ((134 - 55 * k / 63) << 8) | 250;
                self.surface.fill(
                    rect(w * k / 64, 58, w * (k + 1) / 64 - w * k / 64, 2),
                    c as u32,
                    0,
                );
            }
            self.button(rect(w - 676, 13, 130, 34), Tools, "Review / render", false);
            self.button(rect(w - 536, 13, 118, 34), Check, "System check", false);
            self.button(
                rect(w - 408, 13, 133, 34),
                VoiceMode,
                if self.direct {
                    "Direct match"
                } else {
                    "English first"
                },
                false,
            );
            self.button(rect(w - 265, 13, 38, 34), Help, "?", false);
            self.button(rect(w - 218, 13, 78, 34), Files, "AI files", false);
            self.button(
                rect(w - 131, 13, 111, 34),
                Open,
                "Open video",
                self.info.is_some(),
            );
        }
        self.surface
            .fill(stage, if self.info.is_none() { STAGE } else { 0x000000 }, 0);
        if let Some(info) = &self.info {
            self.zones.push(Zone(stage, Play));
            if let Some(movie) = &self.pipes {
                if !movie.image.is_empty() {
                    self.surface.video(stage, &movie.image, info)
                }
            }
            if self.cc {
                if let Some(c) = self
                    .dub
                    .as_ref()
                    .and_then(|d| d.timeline.captions(self.position as u64))
                {
                    let sz = (w / 51).clamp(19, 36);
                    let rh = sz * 3;
                    let r = rect(w / 12, bottom - rh - 14, w * 5 / 6, rh);
                    let mut sh = r;
                    sh.left += 2;
                    sh.top += 2;
                    sh.right += 2;
                    sh.bottom += 2;
                    self.surface
                        .label(sh, &c, sz, 700, 0, CENTER | DT_WORDBREAK);
                    self.surface
                        .label(r, &c, sz, 700, WHITE, CENTER | DT_WORDBREAK)
                }
            }
            if self.waiting && self.playing {
                let r = rect(w / 2 - 138, top + 20, 276, 35);
                self.surface.fill(r, 0x262451, 9);
                self.surface.label(
                    r,
                    if self.dub.is_some() {
                        "Buffering English dialogue…"
                    } else {
                        "Buffering video…"
                    },
                    15,
                    600,
                    ACCENT,
                    CENTER,
                );
            }
        } else {
            self.landing(w, top, bottom - top)
        }
        if hidden {
            return;
        }
        let y = h - 196;
        let active = self.dub.is_some();
        let duration = self.dur().max(1);
        let ahead = self.ahead();
        let text = if self.elapsed > 0 {
            format!("{}   ·   {} s", self.phase, self.elapsed)
        } else {
            self.phase.clone()
        };
        let failed = !self.details.is_empty();
        let accent = if failed {
            ERROR
        } else if active {
            ACCENT
        } else {
            MUTED
        };
        self.surface.fill(rect(23, y + 17, 8, 8), accent, 4);
        self.surface.label(
            rect(41, y + 3, if failed { w - 173 } else { w / 2 - 52 }, 34),
            &text,
            14,
            500,
            accent,
            LEFT,
        );
        if failed {
            self.button(rect(w - 112, y + 6, 91, 29), Details, "Details", false)
        } else {
            let rhs = if active {
                if !self.cpu_models.is_empty() {
                    format!(
                        "CPU · {}    /    CUDA requested for others    ·    {:.1} s ahead",
                        self.cpu_models.join(", "),
                        ahead as f64 / 1000.
                    )
                } else if !self.devices.is_empty() {
                    format!(
                        "{}    ·    {:.1} s ahead",
                        self.devices,
                        ahead as f64 / 1000.
                    )
                } else {
                    "Local processing".into()
                }
            } else {
                "Japanese or Korean  →  English".into()
            };
            self.surface.label(
                rect(w / 2, y + 3, w / 2 - 22, 34),
                &rhs,
                13,
                400,
                MUTED,
                DT_RIGHT,
            )
        }
        self.bar(
            23,
            y + 44,
            w - 46,
            self.position as f64 / duration as f64,
            ahead as f64 / duration as f64,
            Seek,
        );
        let cy = y + 62;
        self.button(rect(21, cy, 53, 36), Back, "−10", false);
        self.button(
            rect(82, cy, 78, 36),
            Play,
            if self.playing { "Pause" } else { "Play" },
            true,
        );
        self.button(rect(168, cy, 53, 36), Forward, "+10", false);
        self.surface.label(
            rect(236, cy, 153, 36),
            &format!("{}   /   {}", clock(self.position), clock(self.dur())),
            15,
            500,
            WHITE,
            LEFT,
        );
        let span = (w - 510).clamp(332, 548) / 4;
        for (i, (name, level, act)) in [
            ("Master", self.volume, Volume),
            ("Background", self.bg, Background),
            ("Original", self.mix, Mix),
            ("Dub", self.dublevel, DubLevel),
        ]
        .into_iter()
        .enumerate()
        {
            let x = w - 105 - (4 - i as i32) * span;
            let label = if span < 110 && i == 1 { "BG" } else { name };
            self.surface.label(
                rect(x, cy - 4, span - 2, 20),
                &format!("{label} {:.0}%", level * 100.),
                12,
                500,
                MUTED,
                CENTER,
            );
            self.bar(x + 10, cy + 26, span - 20, level, 0., act);
        }
        self.button(rect(w - 97, cy, 36, 36), Captions, "CC", self.cc);
        self.button(rect(w - 54, cy, 34, 36), Full, "⇱", false);
        self.surface.fill(rect(21, h - 86, w - 42, 1), 0x32395d, 0);
        let row = h - 76;
        let col = (w - 42 - 4 * 10 - 182) / 4;
        let audio = self
            .info
            .as_ref()
            .and_then(|r| r.audio.get(self.track))
            .cloned()
            .unwrap_or_else(|| "Default".into());
        let source = if !self.external.is_empty() {
            Path::new(&self.external)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else if self.sub == -2 {
            "On-screen English".into()
        } else if self.sub >= 0 {
            format!("Subtitles  {}", self.sub + 1)
        } else {
            ["Speech · Small", "Speech · Medium", "Speech · Large V3"][self.quality].into()
        };
        self.setting(21, row, col, "Audio track", &audio, Audio);
        self.setting(
            21 + col + 10,
            row,
            col,
            "Language",
            LANG[self.language],
            Language,
        );
        self.setting(
            21 + (col + 10) * 2,
            row,
            col,
            "English source",
            &source,
            Source,
        );
        self.setting(
            21 + (col + 10) * 3,
            row,
            col,
            "Device",
            DEV[self.device],
            Device,
        );
        self.button(
            rect(w - 203, row + 23, 182, 39),
            Dub,
            if active {
                "Stop dub"
            } else {
                "Start English dub"
            },
            !active,
        );
    }
    pub fn paint(&mut self) {
        unsafe {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(self.w, &mut ps);
            let mut r = zeroed();
            GetClientRect(self.w, &mut r);
            if r.right > 0 && r.bottom > 0 && self.surface.prepare(dc, r.right, r.bottom) {
                self.draw(r.right, r.bottom);
                BitBlt(dc, 0, 0, r.right, r.bottom, self.surface.dc, 0, 0, SRCCOPY);
            }
            EndPaint(self.w, &ps);
            self.dirty = false;
            self.last_draw = Instant::now()
        }
    }
}
