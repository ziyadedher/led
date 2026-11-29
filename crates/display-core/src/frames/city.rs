//! Night City — a seeded skyline diorama that quietly tells the time
//! of day. Office windows fill up through the morning and empty after
//! six; apartments light up one by one in the evening, a few night
//! owls (and the blue flicker of a TV) stay on at 3 am. The sky runs
//! from dawn glow through day blue and sunset to stars and a moon;
//! headlights and taillights stream along the street with rush-hour
//! density; at night a plane blinks across and the odd shooting star
//! falls. Antenna beacons blink red.
//!
//! Stateless: the layout is a pure function of `seed`, the lighting
//! and occupancy of the injected local time (or of `step` in
//! timelapse mode — a full day every 4 minutes), and the motion of
//! `step`. Each window has its own switch threshold against a smooth
//! occupancy curve, so lights change one at a time, not in bulk.
//!
//! Cost: a row-gradient sky fill plus ~2–3k building/window pixel
//! writes and a handful of sprites — integer math throughout.

use embedded_graphics::{pixelcolor::Rgb888, prelude::*};
use serde::{Deserialize, Serialize};

use crate::frames::kit::{fold_step, hash2, hash3, lerp, scale, sin8, Frame, LocalTime, C3, FB};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum CityTheme {
    /// Warm apartment windows, cool office floors.
    #[default]
    Classic,
    /// Magenta/cyan windows, glowing rooftop signs.
    Neon,
    /// Snowfall, white rooftops and streets.
    Snow,
}

fn d_seed() -> u32 { 7 }
fn d_true() -> bool { true }

/// Persisted shape (panels.mode_config) — everything but `now`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CitySceneConfig {
    /// Skyline layout seed — any integer gives a different city.
    #[serde(default = "d_seed")]
    pub seed: u32,
    #[serde(default)]
    pub theme: CityTheme,
    /// Cars on the street (density follows rush hours).
    #[serde(default = "d_true")]
    pub traffic: bool,
    /// Ignore the clock and run a full day every 4 minutes.
    #[serde(default)]
    pub timelapse: bool,
    /// IANA timezone; `None` = the Pi's local time. Driver-only.
    #[serde(default)]
    pub timezone: Option<String>,
}

impl Default for CitySceneConfig {
    fn default() -> Self {
        Self { seed: d_seed(), theme: CityTheme::Classic, traffic: true, timelapse: false, timezone: None }
    }
}

impl CitySceneConfig {
    #[must_use]
    pub fn into_frame(self, now: LocalTime) -> CityScene {
        CityScene { seed: self.seed, theme: self.theme, traffic: self.traffic, timelapse: self.timelapse, now }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CityScene {
    #[serde(default = "d_seed")]
    pub seed: u32,
    #[serde(default)]
    pub theme: CityTheme,
    #[serde(default = "d_true")]
    pub traffic: bool,
    #[serde(default)]
    pub timelapse: bool,
    #[serde(default = "evening")]
    pub now: LocalTime,
}

fn evening() -> LocalTime {
    LocalTime { hour: 21, minute: 30, ..LocalTime::default() }
}

impl Default for CityScene {
    fn default() -> Self {
        CitySceneConfig::default().into_frame(evening())
    }
}

/* ─── time curves ──────────────────────────────────────────────── */

/// Piecewise-linear keyframe lookup over minutes of the day (Q8 t).
fn keyed<const K: usize, T: Copy>(keys: &[(u32, T); K], m: u32, mix: impl Fn(T, T, u32) -> T) -> T {
    let m = m % 1440;
    let i = keys.iter().rposition(|k| k.0 <= m).unwrap_or(0).min(K - 2);
    let (a, b) = (keys[i], keys[i + 1]);
    mix(a.1, b.1, (m - a.0) * 256 / (b.0 - a.0).max(1))
}

fn mixu(a: u32, b: u32, t: u32) -> u32 {
    (a * (256 - t) + b * t) / 256
}

/// (zenith, horizon, darkness Q8) for minute-of-day `m`.
fn sky(m: u32) -> (C3, C3, u32) {
    type Key = (C3, C3, u32);
    const KEYS: [(u32, Key); 10] = [
        (0, ([2, 3, 12], [10, 12, 32], 256)),
        (300, ([2, 3, 12], [10, 12, 32], 256)),
        (360, ([30, 36, 90], [235, 120, 80], 170)), // dawn
        (420, ([55, 110, 200], [250, 190, 140], 60)),
        (480, ([50, 130, 225], [165, 205, 245], 0)),
        (1050, ([50, 130, 225], [165, 205, 245], 0)),
        (1140, ([60, 60, 140], [255, 115, 50], 90)), // sunset
        (1200, ([22, 20, 64], [125, 50, 95], 190)), // dusk
        (1260, ([4, 5, 18], [18, 18, 44], 250)),
        (1440, ([2, 3, 12], [10, 12, 32], 256)),
    ];
    keyed(&KEYS, m, |a: Key, b: Key, t| (lerp(a.0, b.0, t), lerp(a.1, b.1, t), mixu(a.2, b.2, t)))
}

fn office_occ(m: u32) -> u32 {
    const K: [(u32, u32); 9] = [(0, 6), (390, 12), (510, 200), (720, 185), (1020, 175), (1140, 55), (1320, 18), (1380, 8), (1440, 6)];
    keyed(&K, m, mixu)
}

fn home_occ(m: u32) -> u32 {
    const K: [(u32, u32); 10] = [(0, 32), (120, 14), (330, 10), (390, 95), (510, 35), (960, 50), (1110, 175), (1320, 150), (1410, 60), (1440, 32)];
    keyed(&K, m, mixu)
}

fn traffic_occ(m: u32) -> u32 {
    const K: [(u32, u32); 10] = [(0, 30), (240, 15), (420, 160), (510, 250), (600, 130), (960, 150), (1050, 250), (1170, 150), (1320, 70), (1440, 30)];
    keyed(&K, m, mixu)
}

/* ─── layout ───────────────────────────────────────────────────── */

const STREET: i32 = 57; // first street row

#[derive(Clone, Copy, PartialEq, Eq)]
enum Roof {
    Flat,
    Antenna,
    WaterTower,
    Stepped,
}

#[derive(Clone, Copy)]
struct Bld {
    x: i32,
    w: i32,
    top: i32,
    office: bool,
    roof: Roof,
    id: u32,
    back: bool,
}

/// Seeded skyline: a dim back row, then the front row with windows.
#[allow(clippy::cast_possible_wrap)]
fn layout(seed: u32) -> Vec<Bld> {
    let mut out = Vec::with_capacity(24);
    for (back, base_h, var_h) in [(true, 24, 20), (false, 12, 26)] {
        let mut x = if back { -2 } else { -1 };
        let mut i = 0u32;
        while x < FB as i32 {
            let h = hash3(seed, i, u32::from(back));
            let w = if back { 5 + (h % 6) as i32 } else { 7 + (h % 6) as i32 };
            let office = (h >> 8) & 1 == 0 && !back;
            let height = base_h + ((h >> 12) % var_h) as i32 + if office { 6 } else { 0 };
            let roof = match (h >> 20) % 7 {
                0 | 1 => Roof::Antenna,
                2 if !office => Roof::WaterTower,
                3 => Roof::Stepped,
                _ => Roof::Flat,
            };
            out.push(Bld { x, w, top: STREET - height.min(46), office, roof, id: h, back });
            x += w + if back { 0 } else { (h >> 24) as i32 % 2 };
            i += 1;
        }
    }
    out
}

/* ─── render ───────────────────────────────────────────────────── */

#[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::too_many_lines)]
pub fn render<D>(scene: &CityScene, step: usize, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    // Minute of day in Q4 (sub-minute resolution for smooth fades).
    let m16 = if scene.timelapse {
        // 1440 minutes per 14 400 steps: one day per 4 minutes.
        fold_step(step, 1.6, 1440 * 16)
    } else {
        let n = scene.now.sanitized();
        (u32::from(n.hour) * 60 + u32::from(n.minute)) * 16 + u32::from(n.second) * 16 / 60
    };
    let m = m16 / 16;
    let (zenith, horizon, dark) = sky(m);
    let light = 256 - dark;
    let theme = scene.theme;

    let mut f = Frame::new();

    // Sky gradient, rows 0..STREET.
    for y in 0..STREET {
        let t = (y as u32 * 256 / STREET as u32).pow(2) / 256;
        let row = lerp(zenith, horizon, t);
        for x in 0..FB as i32 {
            f.set(x, y, row);
        }
    }

    // Stars + moon at night, sun by day.
    if dark > 120 {
        let a = (dark - 120) * 2;
        for k in 0..40u32 {
            let h = hash2(k, scene.seed ^ 0x57a2);
            let (x, y) = ((h % 64) as i32, ((h >> 8) % 34) as i32);
            let tw = sin8((step as u32 / 3).wrapping_add(h >> 16)) + 1024;
            let b = a * (60 + tw as u32 * 140 / 2048) / 256;
            f.add(x, y, scale([210, 215, 255], b));
        }
        // Moon arcs 20:00 → 06:00.
        let since = (m + 1440 - 1200) % 1440;
        if since < 600 {
            let (mx, my) = arc(since, 600);
            disc(&mut f, mx, my, 3, scale([235, 230, 200], 64 + a / 2));
            // Crescent bite.
            disc(&mut f, mx + 2, my - 1, 2, lerp(zenith, horizon, 40));
        }
    }
    if (375..1155).contains(&m) {
        let (sx, sy) = arc(m - 375, 780);
        let warm = if !(450..=1080).contains(&m) { [255, 140, 60] } else { [255, 235, 170] };
        disc(&mut f, sx, sy, 2, warm);
    }

    // Night-only events: a plane every ~2.5 min, shooting stars.
    if dark > 150 {
        let pt = (step % 9000) as i32;
        if pt < 1500 {
            let x = -4 + pt * 72 / 1500;
            let y = 7 + (hash2(step as u32 / 9000, 3) % 8) as i32;
            f.set(x, y, [60, 60, 70]);
            f.set(x + 1, y, [60, 60, 70]);
            if pt % 60 < 6 {
                f.set(x + 1, y - 1, [255, 255, 255]);
            }
            f.set(x, y + 1, if pt % 40 < 20 { [255, 40, 40] } else { [0, 0, 0] });
        }
        let st = step % 2700;
        let k = step / 2700;
        if st < 14 && hash2(k as u32, 11) & 1 == 0 {
            let h = hash2(k as u32, 12);
            let (x0, y0) = (10 + (h % 40) as i32, 2 + ((h >> 8) % 12) as i32);
            for back in 0..5 {
                let s = st as i32 - back;
                if s >= 0 {
                    f.add(x0 + s * 2, y0 + s, scale([255, 255, 230], 220 - back as u32 * 45));
                }
            }
        }
    }

    // Buildings.
    let blds = layout(scene.seed);
    let occ_office = office_occ(m);
    let occ_home = home_occ(m);
    let beacon_on = (step / 30) & 1 == 0;
    for b in &blds {
        let facade_day: C3 = if b.back {
            [120, 130, 150]
        } else if b.office {
            [110, 125, 140]
        } else {
            [140, 110, 95]
        };
        let facade_night: C3 = if b.back { [12, 12, 26] } else { [6, 6, 12] };
        let mut facade = lerp(facade_night, lerp(facade_day, horizon, 50), light);
        if b.back {
            // Atmospheric perspective: the back row melts into the sky.
            facade = lerp(facade, horizon, 70);
        }
        let shade = scale(facade, 200);
        for y in b.top..STREET {
            for x in b.x..b.x + b.w {
                let c = if x == b.x + b.w - 1 { shade } else { facade };
                f.set(x, y, c);
            }
        }
        // Roofs.
        let cx = b.x + b.w / 2;
        match b.roof {
            Roof::Antenna => {
                for y in b.top - 4..b.top {
                    f.set(cx, y, scale(facade, 180));
                }
                if beacon_on && dark > 60 {
                    f.set(cx, b.top - 5, [255, 30, 30]);
                } else {
                    f.set(cx, b.top - 5, scale(facade, 180));
                }
            }
            Roof::WaterTower => {
                f.fill_rect(cx - 1, b.top - 3, 3, 2, scale(facade, 230));
                f.set(cx - 1, b.top - 1, shade);
                f.set(cx + 1, b.top - 1, shade);
            }
            Roof::Stepped => f.fill_rect(b.x + 1, b.top - 2, b.w - 2, 2, facade),
            Roof::Flat => {}
        }
        if theme == CityTheme::Snow {
            for x in b.x..b.x + b.w {
                f.set(x, b.top, lerp([235, 240, 255], [70, 75, 100], dark));
            }
        }
        if theme == CityTheme::Neon && !b.back && b.id % 3 == 0 && dark > 80 {
            // Rooftop sign bar, slowly pulsing.
            let neon: C3 = if b.id % 2 == 0 { [255, 40, 200] } else { [40, 240, 255] };
            let p = (sin8((step as u32 / 2).wrapping_add(b.id)) + 1024) as u32 / 16 + 128;
            for x in b.x + 1..b.x + b.w - 1 {
                f.set(x, b.top - 1, scale(neon, p));
            }
        }

        // Windows: 1-px panes on a 2-px pitch.
        let occ = if b.office { occ_office } else { occ_home };
        let mut wy = b.top + 2;
        let mut row = 0u32;
        while wy < STREET - 1 {
            let mut wx = b.x + 1;
            let mut col = 0u32;
            while wx < b.x + b.w - 1 {
                let h = hash3(b.id, col, row);
                // Back row: sparse, dim.
                let thresh = if b.back { (h & 0xff) * 3 } else { h & 0xff };
                let on = thresh < occ;
                let pane = if on {
                    let warm: C3 = match (theme, b.office) {
                        (CityTheme::Neon, _) => [[255, 60, 210], [60, 230, 255], [255, 210, 90]][(h >> 9) as usize % 3],
                        (_, true) => [215, 228, 255],
                        (_, false) => [255, 196, 110],
                    };
                    // TV flicker in a few homes after dark.
                    let tv = !b.office && (h >> 10).is_multiple_of(11) && dark > 150;
                    let c = if tv {
                        let fl = hash3(h, (step / 7) as u32, 1) >> 25;
                        lerp([90, 120, 255], [200, 220, 255], fl * 2)
                    } else {
                        warm
                    };
                    let glow = 70 + dark * 186 / 256;
                    let c = if b.back { scale(c, glow / 3) } else { scale(c, glow) };
                    lerp(scale(facade, 140), c, 64 + dark * 192 / 256)
                } else if light > 128 && !b.back {
                    // Daytime: dark glass with a sky reflection.
                    lerp(scale(facade, 150), zenith, 70)
                } else {
                    scale(facade, if b.back { 256 } else { 120 })
                };
                f.set(wx, wy, pane);
                wx += 2;
                col += 1;
            }
            wy += if b.office { 2 } else { 3 };
            row += 1;
        }
    }

    // Street.
    let road: C3 = match theme {
        CityTheme::Snow => lerp([210, 215, 230], [40, 42, 55], dark),
        _ => lerp([70, 72, 80], [14, 14, 18], dark),
    };
    for y in STREET..FB as i32 {
        for x in 0..FB as i32 {
            f.set(x, y, road);
        }
    }
    for x in 0..FB as i32 {
        f.set(x, STREET, scale(road, 160));
        if (x / 3) % 2 == 0 {
            f.set(x, 60, lerp(road, [230, 200, 90], 60 + light / 3));
        }
    }
    // Street lamps pool light at night.
    if dark > 100 {
        for lx in (6..64).step_by(16) {
            for dx in -3i32..=3 {
                let a = (dark - 100) * (4 - dx.unsigned_abs()) / 8;
                f.blend(lx + dx, STREET + 1, [255, 190, 100], a);
            }
            f.set(lx, STREET - 1, [255, 220, 150]);
        }
    }

    if scene.traffic {
        let occ = traffic_occ(m);
        for lane in 0..2u32 {
            let y = if lane == 0 { 59 } else { 62 };
            for k in 0..7u32 {
                let h = hash2(k, lane + 40);
                if (h & 0xff) >= occ {
                    continue;
                }
                // Each car laps an 84-px loop at its own speed.
                let v = 0.18 + (h >> 8) as f32 % 10.0 * 0.02;
                let pos = (fold_step(step, v * 16.0, 84 * 16) / 16 + (h >> 16) % 84) as i32 % 84 - 10;
                let (x, dir) = if lane == 0 { (pos, 1) } else { (73 - pos - 10, -1) };
                let body: C3 = [[200, 40, 40], [40, 90, 200], [220, 220, 220], [230, 180, 40], [60, 160, 90]][(h >> 20) as usize % 5];
                let body = lerp(scale(body, 60), body, light);
                for dx in 0..4 {
                    f.set(x + dx, y, body);
                }
                f.set(x + 1, y - 1, scale(body, 200));
                f.set(x + 2, y - 1, scale(body, 200));
                let (front, rear) = if dir > 0 { (x + 3, x) } else { (x, x + 3) };
                if dark > 80 {
                    f.set(front, y, [255, 250, 220]);
                    f.add(front + dir, y, [90, 90, 70]);
                    f.add(front + 2 * dir, y, [35, 35, 25]);
                    f.set(rear, y, [255, 30, 30]);
                }
            }
        }
    }

    if theme == CityTheme::Snow {
        for k in 0..70u32 {
            let h = hash2(k, 0x5e0);
            let fall = fold_step(step, 0.25 + (h % 5) as f32 * 0.06, 64 * 16) / 16;
            let y = ((fall + (h >> 8) % 64) % 64) as i32;
            let x = ((h >> 16) % 64) as i32 + sin8((fall * 8).wrapping_add(h)) * 2 / 1024;
            f.blend(x, y, [255, 255, 255], 170);
        }
    }

    f.flush(canvas)
}

/// Celestial arc across the sky: progress `p` of `span` minutes.
#[allow(clippy::cast_possible_wrap)]
fn arc(p: u32, span: u32) -> (i32, i32) {
    let u = p * 256 / span.max(1);
    let x = 4 + (u * 56 / 256) as i32;
    let y = 34 - sin8(u / 2) * 28 / 1024;
    (x, y)
}

fn disc(f: &mut Frame, cx: i32, cy: i32, r: i32, c: C3) {
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r * r + 1 {
                f.set(cx + dx, cy + dy, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offices_empty_at_night_and_fill_by_day() {
        assert!(office_occ(3 * 60) < 20);
        assert!(office_occ(11 * 60) > 150);
        assert!(home_occ(20 * 60) > home_occ(13 * 60));
    }

    #[test]
    fn layout_spans_the_panel() {
        let b = layout(123);
        let front_end = b.iter().filter(|b| !b.back).map(|b| b.x + b.w).max().unwrap();
        assert!(front_end >= 64);
    }
}
