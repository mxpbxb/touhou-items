//! Yukari's, Remilia's, Flandre's and Letty's own danmaku spells (Lunatic's Magic page asks for one with its
//! tag), after spells of theirs that no spell card here has:
//! - Yukari's Barrier "Quadruple Barrier": four squares of talismans, one in another, spread from her.
//! - Remilia's Scarlet Sign "Scarlet Meister": a wide sweep of great red shots, each trailing small ones.
//! - Flandre's Taboo "Cranberry Trap": two rings around what she looks at close in on it.
//! - Letty's "Winter Sign": rings of ice burst out all around her, and freeze as Cirno's do.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::{ServerHost, Text};

use crate::items::{color, sound};
use crate::pattern::Fire;
use crate::sdk::{Caster, SpellHost};
use crate::seiga::{has_tag, hunger, pay_levels, pe_boost};
use crate::shot::{form, shot_full};
use crate::vec::{V3, angle, v3};

pub const BARRIER_TAG: &str = "thkaguyamod.yukari_fire";
pub const MEISTER_TAG: &str = "thkaguyamod.remilia_fire";
pub const TRAP_TAG: &str = "thkaguyamod.flandre_fire";
pub const WINTER_TAG: &str = "thkaguyamod.letty_fire";
const TAGS: [&str; 4] = [BARRIER_TAG, MEISTER_TAG, TRAP_TAG, WINTER_TAG];

/// A cast costs a level of experience (VEXP first, at double) and a food point.
const TENTHS: u32 = 20;
const LEVELS: f32 = 1.0;
const HUNGER: i32 = 8;
const RECHARGE: u64 = 8 * 20;

const BARRIER_DAMAGE: f32 = 4.0;
const MEISTER_DAMAGE: f32 = 7.0;
const MEISTER_TRAIL: f32 = 3.0;
const TRAP_DAMAGE: f32 = 4.0;
/// How far off the trap closes when she looks at nothing, and its radius.
const TRAP_AT: f64 = 8.0;
const TRAP_RADIUS: f64 = 5.0;
const WINTER_DAMAGE: f32 = 3.0;

/// Ticks so far, and when each player's is ready again.
static NOW: Mutex<u64> = Mutex::new(0);
static READY: LazyLock<Mutex<HashMap<u128, u64>>> = LazyLock::new(Default::default);

/// The offsets of `side` shots on each side of a square of half-width `half`.
fn square(half: f64, side: i32) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for i in 0..side {
        let t = -half + 2.0 * half * f64::from(i) / f64::from(side);
        out.extend([(t, -half), (half, t), (-t, half), (-half, -t)]);
    }
    out
}

fn barrier(f: &mut Fire<'_>, feet: V3, yaw: f32, boost: f32) {
    let colors = [color::PURPLE, color::RED, color::BLUE, color::PURPLE];
    let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
    for ring in 0..4 {
        let half = 1.2 + 0.8 * f64::from(ring);
        for (n, (x, z)) in square(half, 4 + ring).into_iter().enumerate() {
            // Turned to face as she does; it keeps its shape as it spreads, for each goes the
            // faster the farther out it is.
            let off = v3(x * cos - z * sin, 0.0, x * sin + z * cos);
            let from = feet + off + v3(0.0, if n % 2 == 0 { 0.6 } else { 1.3 }, 0.0);
            let speed = 0.35 * off.length() / half;
            let d = shot_full(form::TALISMAN, colors[ring as usize], 0.4, BARRIER_DAMAGE * boost, ring * 5, 45, 0);
            f.shot(from, off.normalize(), 0.0, speed, speed, 0.0, V3::ZERO, d);
        }
    }
}

fn meister(f: &mut Fire<'_>, from: V3, yaw: f32, pitch: f32, boost: f32) {
    for i in 0..9 {
        let way = yaw - 48.0 + 12.0 * i as f32;
        let great = shot_full(form::BIG, color::RED, 0.9, MEISTER_DAMAGE * boost, i * 2, 45, 0);
        f.shot(from, angle(way, pitch), 0.0, 1.3, 1.3, 0.0, V3::ZERO, great);
        for k in 0..4 {
            let aside = (f.rng.float() - 0.5) * 9.0;
            let up = (f.rng.float() - 0.5) * 6.0;
            let speed = 1.1 - 0.15 * f64::from(k);
            let small = shot_full(form::SMALL, color::RED, 0.3, MEISTER_TRAIL * boost, i * 2 + 1, 50, 0);
            f.shot(from, angle(way + aside, pitch + up), 0.0, speed, speed, 0.0, V3::ZERO, small);
        }
    }
}

fn trap(f: &mut Fire<'_>, at: V3, boost: f32) {
    for (ring, (n, tint, high)) in [(16, color::RED, 0.0_f32), (12, color::PURPLE, 40.0)].into_iter().enumerate() {
        for i in 0..n {
            let out = angle(360.0 * i as f32 / n as f32, -high);
            // A shot's time counts its delay.
            let delay = 8 + 12 * ring as i32 + i % 4 * 2;
            let d = shot_full(form::MEDIUM, tint, 0.4, TRAP_DAMAGE * boost, delay, delay + 16, 0);
            f.shot(at + out * TRAP_RADIUS, -out, 0.0, 0.25, 0.8, 0.05, V3::ZERO, d);
        }
    }
}

/// Five rings of ice, each a little after the last: level, and a little up and down.
fn winter(f: &mut Fire<'_>, at: V3, boost: f32) {
    for (ring, pitch) in [0.0_f32, -14.0, 10.0, -28.0, 0.0].into_iter().enumerate() {
        for i in 0..16 {
            let out = angle(22.5 * i as f32 + 11.25 * (ring % 2) as f32, pitch);
            let delay = 4 * ring as i32;
            let d = shot_full(form::CRYSTAL, color::AQUA, 0.3, WINTER_DAMAGE * boost, delay, delay + 20, 0);
            f.shot(at + out * 0.8, out, 0.0, 0.5, 0.5, 0.0, V3::ZERO, d);
        }
    }
}

fn fire(host: &mut dyn ServerHost, p: &Caster, tag: &str, now: u64) {
    let me = p.entity_id as u32;
    if let Some(ready) = READY.lock().ok().and_then(|r| r.get(&p.uuid).copied()).filter(|r| now < *r) {
        host.action_bar(p.uuid, Text::literal(format!("Recharging: {}s", (ready - now).div_ceil(20))));
        return;
    }
    if !pay_levels(host, p, TENTHS, LEVELS) {
        host.action_bar(p.uuid, Text::literal("Needs experience or VEXP"));
        return;
    }
    if p.game_mode != 1 {
        hunger(host, p, HUNGER);
    }
    if let Ok(mut r) = READY.lock() {
        r.retain(|_, t| now < *t);
        r.insert(p.uuid, now + RECHARGE);
    }
    let boost = pe_boost(host, me);
    let feet = V3::from_array(p.position);
    let look = angle(p.yaw, p.pitch);
    let eye = feet + v3(0.0, f64::from(p.eye_height), 0.0);
    let noise = match tag {
        BARRIER_TAG => {
            crate::fire_now(&p.dimension, me, |f| barrier(f, feet, p.yaw, boost));
            ("minecraft:entity.evoker.cast_spell", 0.7)
        }
        MEISTER_TAG => {
            crate::fire_now(&p.dimension, me, |f| meister(f, eye + look * 0.8, p.yaw, p.pitch, boost));
            ("minecraft:entity.blaze.shoot", 0.6)
        }
        WINTER_TAG => {
            let middle = feet + v3(0.0, f64::from(p.eye_height) * 0.6, 0.0);
            crate::cirno::chill(crate::fire_now(&p.dimension, me, |f| winter(f, middle, boost)));
            ("minecraft:block.glass.break", 0.8)
        }
        _ => {
            let at = crate::find_target(host, p).map_or(eye + look * TRAP_AT, |(_, at)| at);
            crate::fire_now(&p.dimension, me, |f| trap(f, at, boost));
            ("minecraft:entity.vex.charge", 0.7)
        }
    };
    sound(host, p, noise.0, noise.1);
}

pub fn tick(host: &mut dyn ServerHost) {
    let now = NOW.lock().map_or(0, |mut n| {
        *n += 1;
        *n
    });
    for p in host.casters() {
        let me = p.entity_id as u32;
        for tag in TAGS {
            if has_tag(host, me, tag) {
                if let Some(e) = host.entity(me) {
                    let _ = e.remove_tag(host, tag);
                }
                fire(host, &p, tag, now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shot::Shot;
    use crate::vec::Rng;

    fn shots(f: impl FnOnce(&mut Fire<'_>)) -> Vec<Shot> {
        let (mut out, mut rng) = (Vec::new(), Rng::new(7));
        f(&mut Fire { out: &mut out, rng: &mut rng });
        out
    }

    #[test]
    fn the_barrier_is_four_squares_that_keep_their_shape() {
        let mut all = shots(|f| barrier(f, V3::ZERO, 0.0, 1.0));
        assert_eq!(all.len(), 4 * (4 + 5 + 6 + 7));
        for s in &mut all {
            while s.count < 20 {
                assert!(s.step());
            }
        }
        for ring in all.chunk_by(|a, b| a.delay == b.delay) {
            let half = |s: &Shot| s.pos.x.abs().max(s.pos.z.abs());
            assert!(ring.iter().all(|s| (half(s) - half(&ring[0])).abs() < 1e-3), "still a square");
            assert!(half(&ring[0]) > 5.0);
        }
    }

    #[test]
    fn the_trap_closes_on_its_middle() {
        let at = v3(3.0, 70.0, -4.0);
        for mut s in shots(|f| trap(f, at, 1.0)) {
            let mut near = f64::MAX;
            while s.step() {
                near = near.min((s.pos - at).length());
            }
            assert!(near < 0.5, "{near}");
        }
    }

    #[test]
    fn winter_reaches_all_around() {
        let at = v3(0.0, 64.0, 0.0);
        let mut all = shots(|f| winter(f, at, 1.0));
        assert_eq!(all.len(), 80);
        for s in &mut all {
            let mut far = 0.0_f64;
            while s.step() {
                far = far.max((s.pos - at).length());
            }
            assert!((7.0..13.0).contains(&far), "{far}");
        }
        for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            assert!(all.iter().any(|s| s.pos.x * x + s.pos.z * z > 5.0));
        }
    }

    #[test]
    fn the_sweep_has_nine_great_shots() {
        let all = shots(|f| meister(f, V3::ZERO, 0.0, 0.0, 1.0));
        assert_eq!(all.iter().filter(|s| s.form == form::BIG).count(), 9);
        assert_eq!(all.len(), 45);
    }
}
