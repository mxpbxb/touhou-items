//! Junko's purification (Lunatic's Magic page asks for each spell with its tag):
//! - Steal Danmaku: for 15 seconds, danmaku that goes past her within a few blocks without hitting
//!   her is hers. Touhou Mobs keeps its own shots, so it reads [`STEALING`] on her, takes those that
//!   pass her the same way, and says how many with [`STOLEN`].
//! - Purify Danmaku: what she holds gathers for a moment and goes out where she looks, in a shape
//!   that depends on how many she had; the longer it gathers, the more there are.
//!
//! She also charges danmaku further than anyone, and alone can charge a spell card: held, then let
//! go, up to [`CARD_BONUS`] stronger. An awake heart makes all of it better.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::{Hand, ItemPlace, ServerHost, Text};

use crate::items::{color, sound};
use crate::pattern::Fire;
use crate::rt::{cross, jnorm};
use crate::sdk::{Caster, SpellHost};
use crate::seiga::{hunger, pay_levels, pe_boost};
use crate::shot::{Shot, form, laser, shot_full};
use crate::vec::{V3, angle, v3};

pub const STEAL_TAG: &str = "thkaguyamod.junko_steal";
pub const PURIFY_TAG: &str = "thkaguyamod.junko_fire";
/// On her while she steals and has room, with her reach in tenths of a block after it.
const STEALING: &str = "thkaguyamod.stealing.";
/// Shots another mod took for her, to add to hers.
const STOLEN: &str = "thkaguyamod.stolen.";
const JUNKO_TAG: &str = "gensokyo_flight.perk.junko";
const AWAKE_TAG: &str = "gensokyo_flight.heart_awake";

const STEAL_TICKS: u64 = 15 * 20;
const STEAL_REST: u64 = 60 * 20;
/// Two food points, saturation first.
const STEAL_HUNGER: i32 = 16;
/// A level of experience, or two of VEXP first.
const PURIFY_TENTHS: u32 = 20;
const PURIFY_LEVELS: f32 = 1.0;
const DAMAGE: f32 = 4.0;
/// How much harder her danmaku strikes, fully charged.
pub const CHARGE_BONUS: f32 = 0.15;
/// And her spell cards.
pub const CARD_BONUS: f32 = 0.10;
const CARD_TICKS: u32 = 40;
/// A held use key clicks again every few ticks: a longer gap is a let-go.
const LET_GO: u64 = 6;

/// What an awake heart betters.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Power {
    radius: f64,
    most: u32,
    gather: u32,
    more: f32,
}

fn power(awake: bool) -> Power {
    if awake {
        Power { radius: 4.0, most: 60, gather: 40, more: 1.0 }
    } else {
        Power { radius: 3.0, most: 40, gather: 60, more: 0.5 }
    }
}

#[derive(Clone, Default)]
struct Her {
    me: u32,
    dimension: String,
    was: V3,
    now: V3,
    radius: f64,
    most: u32,
    until: u64,
    ready: u64,
    stored: u32,
    told: u32,
    gathering: Option<u32>,
    sneaking: bool,
}

struct Held {
    hand: Hand,
    item: String,
    ticks: u32,
    click: u64,
}

static NOW: Mutex<u64> = Mutex::new(0);
static HERS: LazyLock<Mutex<HashMap<u128, Her>>> = LazyLock::new(Default::default);
static CARDS: LazyLock<Mutex<HashMap<u128, Held>>> = LazyLock::new(Default::default);

fn now() -> u64 {
    NOW.lock().map_or(0, |n| *n)
}

fn dot(a: V3, b: V3) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// Whether what went from `prev` to `pos` came nearest a body that went from `was` to `now` in this
/// very move, and within `radius` of it: it went past, whichever of them moved.
pub fn passes(was: V3, now: V3, prev: V3, pos: V3, radius: f64) -> bool {
    let (a, b) = (prev - was, pos - now);
    let d = b - a;
    let long = dot(d, d);
    if long < 1e-9 || dot(a, d) >= 0.0 || dot(b, d) < 0.0 {
        return false;
    }
    (a + d * (-dot(a, d) / long)).length() <= radius
}

/// After the shots of `dimension` moved and hit: those that went past a stealing Junko are hers.
pub fn steal(shots: &mut [Shot], dimension: &str) {
    let now = now();
    let Ok(mut hers) = HERS.lock() else { return };
    for (_, h) in hers.iter_mut().filter(|(_, h)| h.until > now && h.dimension == dimension) {
        for s in shots.iter_mut() {
            if h.stored >= h.most {
                break;
            }
            if s.dead || !s.solid() || s.laser != laser::NONE || s.form == form::FAMILIAR || s.owner == h.me {
                continue;
            }
            if passes(h.was, h.now, s.prev, s.pos, h.radius) {
                s.dead = true;
                h.stored += 1;
            }
        }
    }
}

/// Other mods' danmaku (`foreign`): where each near a stealing Junko was a tick
/// ago, by her and it.
static BULLETS: LazyLock<Mutex<HashMap<(u32, u32), V3>>> = LazyLock::new(Default::default);

/// Takes up to `room` of them that went past `h`: how many.
fn take_bullets(host: &mut dyn ServerHost, h: &Her, room: u32) -> u32 {
    // As far as a fast one goes in a tick, past her reach.
    let near = crate::foreign::near(host, &h.dimension, h.now, h.radius + 5.0, h.me);
    let Ok(mut known) = BULLETS.lock() else { return 0 };
    let old: HashMap<u32, V3> = known.iter().filter(|(k, _)| k.0 == h.me).map(|(k, v)| (k.1, *v)).collect();
    known.retain(|k, _| k.0 != h.me);
    let mut took = 0;
    for b in near {
        let (e, pos) = (b.entity, b.pos);
        // New to her: where its motion says it came from.
        let from = old.get(&e.id()).copied().unwrap_or(pos - b.motion);
        if took < room && passes(h.was, h.now, from, pos, h.radius) && e.remove(host, mod_api::RemovalReason::Discarded) {
            took += 1;
        } else {
            known.insert((h.me, e.id()), pos);
        }
    }
    took
}

/// The shape what she stored comes out in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Spear,
    Fan,
    Rings,
    Star,
    Lotus,
}

fn shape_of(stored: u32) -> Shape {
    match stored {
        0..=7 => Shape::Spear,
        8..=15 => Shape::Fan,
        16..=27 => Shape::Rings,
        28..=43 => Shape::Star,
        _ => Shape::Lotus,
    }
}

impl Shape {
    fn name(self) -> &'static str {
        match self {
            Shape::Spear => "spear",
            Shape::Fan => "fan",
            Shape::Rings => "rings",
            Shape::Star => "star",
            Shape::Lotus => "lotus",
        }
    }
}

/// How many go out, of `stored`, gathered to `share` of the most.
fn count(stored: u32, share: f32, more: f32) -> u32 {
    stored + (stored as f32 * more * share.clamp(0.0, 1.0)).round() as u32
}

/// Point `t` (0 to 1) round a five-pointed star, across and up.
fn star(t: f64) -> (f64, f64) {
    let at = t.rem_euclid(1.0) * 10.0;
    let corner = |i: usize| {
        let far = if i % 2 == 0 { 1.0 } else { 0.42 };
        let (sin, cos) = (i as f64 * 36.0).to_radians().sin_cos();
        (sin * far, cos * far)
    };
    let i = at as usize;
    let (a, b, part) = (corner(i), corner(i + 1), at - i as f64);
    (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part)
}

fn purify(f: &mut Fire<'_>, shape: Shape, n: u32, from: V3, look: V3, damage: f32) {
    let right = jnorm(cross(look, v3(0.0, 1.0, 0.0)));
    let right = if right.length() < 0.5 { v3(1.0, 0.0, 0.0) } else { right };
    let up = cross(right, look);
    let mut one = |way: V3, form: u8, size: f32, delay: i32, speed: f64| {
        let d = shot_full(form, color::WHITE, size, damage, delay, delay + 60, 0);
        f.shot(from, jnorm(way), 0.0, speed, speed, 0.0, V3::ZERO, d);
    };
    for i in 0..n {
        let part = f64::from(i) / f64::from(n);
        match shape {
            Shape::Spear => one(look, form::LIGHT, 0.4, i as i32 * 2, 1.8),
            Shape::Fan => {
                let turn = (f64::from(i) / f64::from(n - 1) - 0.5) * 90.0_f64.to_radians();
                one(look * turn.cos() + right * turn.sin(), form::BUTTERFLY, 0.4, 0, 1.2);
            }
            Shape::Rings => {
                let ring = f64::from(i % 3) + 1.0;
                let (sin, cos) = (part * std::f64::consts::TAU).sin_cos();
                let out = (ring * 7.0).to_radians().tan();
                one(look + (right * cos + up * sin) * out, form::CIRCLE, 0.4, (i % 3) as i32 * 3, 1.2);
            }
            Shape::Star => {
                let (x, y) = star(part);
                one(look + (right * x + up * y) * 0.45, form::STAR, 0.5, 0, 1.0);
            }
            Shape::Lotus => {
                let y = 1.0 - 2.0 * (part + 0.5 / f64::from(n));
                let (sin, cos) = (f64::from(i) * 2.399_963).sin_cos();
                let flat = (1.0 - y * y).sqrt();
                one(v3(cos * flat, y, sin * flat), form::BIG_LIGHT, 0.5, (i % 2) as i32 * 8, 0.7);
            }
        }
    }
}

fn bar(host: &mut dyn ServerHost, p: &Caster, text: String) {
    host.action_bar(p.uuid, Text::literal(text));
}

/// Whether `p` plays Junko (or has everyone's gifts): the one who can charge a card.
pub fn is(host: &dyn ServerHost, p: &Caster) -> bool {
    crate::seiga::has_tag(host, p.entity_id as u32, JUNKO_TAG)
}

/// Her use key clicks with a spell card: it charges until she lets go.
pub fn hold(p: &Caster, hand: Hand, item: &str) {
    let now = now();
    let Ok(mut cards) = CARDS.lock() else { return };
    let c = cards.entry(p.uuid).or_insert_with(|| Held { hand, item: item.to_owned(), ticks: 0, click: now });
    if c.hand == hand && c.item == item {
        c.click = now;
    } else if now - c.click > LET_GO {
        *c = Held { hand, item: item.to_owned(), ticks: 0, click: now };
    }
}

fn card(host: &mut dyn ServerHost, p: &Caster) {
    let now = now();
    let let_go = {
        let Ok(mut cards) = CARDS.lock() else { return };
        let Some(c) = cards.get_mut(&p.uuid) else { return };
        if now - c.click <= LET_GO {
            c.ticks = (c.ticks + 1).min(CARD_TICKS);
            let share = c.ticks * 100 / CARD_TICKS;
            drop(cards);
            bar(host, p, format!("Charging the card: {share}%"));
            return;
        }
        cards.remove(&p.uuid)
    };
    let Some(c) = let_go else { return };
    let Some(stack) = (ItemPlace::PlayerHand { player: p.uuid, hand: c.hand }).stack(host) else { return };
    if stack.item().id(host) == c.item && p.health > 0.0 {
        // A tap's own wait to be told from a hold is no charge.
        let share = c.ticks.saturating_sub(LET_GO as u32) as f32 / (CARD_TICKS - LET_GO as u32) as f32;
        crate::declare(host, p, c.hand, &stack, 1.0 + CARD_BONUS * share);
    }
}

/// Each server tick.
pub fn tick(host: &mut dyn ServerHost) {
    let now = NOW.lock().map_or(0, |mut n| {
        *n += 1;
        *n
    });
    let casters = host.casters();
    let online = |id: &u128| casters.iter().any(|p| p.uuid == *id);
    HERS.lock().ok().map(|mut h| h.retain(|id, _| online(id)));
    CARDS.lock().ok().map(|mut c| c.retain(|id, _| online(id)));
    for p in &casters {
        card(host, p);
        let me = p.entity_id as u32;
        let Some(e) = host.entity(me) else { continue };
        let tags = e.tags(host).unwrap_or_default();
        let mut stolen = 0;
        for t in tags.iter() {
            if let Some(n) = t.strip_prefix(STOLEN) {
                stolen += n.parse::<u32>().unwrap_or(0);
                let _ = e.remove_tag(host, t);
            }
        }
        let asked = |tag: &str| tags.iter().any(|t| t == tag);
        let (steal, fire) = (asked(STEAL_TAG), asked(PURIFY_TAG));
        for (on, tag) in [(steal, STEAL_TAG), (fire, PURIFY_TAG)] {
            if on {
                let _ = e.remove_tag(host, tag);
            }
        }
        let known = HERS.lock().ok().and_then(|h| h.get(&p.uuid).cloned());
        if known.is_none() && !steal && !fire {
            // The tag stays on a body saved while she stole.
            for t in tags.iter().filter(|t| t.starts_with(STEALING)) {
                let _ = e.remove_tag(host, t);
            }
            continue;
        }
        let mut h = known.unwrap_or_default();
        let awake = asked(AWAKE_TAG);
        let with = power(awake);
        let middle = V3::from_array(p.position) + v3(0.0, f64::from(p.eye_height) * 0.6, 0.0);
        let far = (middle - h.now).length() > 4.0 || h.dimension != p.dimension;
        h.me = me;
        h.was = if far { middle } else { h.now };
        h.now = middle;
        h.dimension.clone_from(&p.dimension);
        (h.radius, h.most) = (with.radius, with.most);
        if h.until > now && !far {
            stolen += take_bullets(host, &h, with.most.saturating_sub(h.stored + stolen));
        }
        h.stored = (h.stored + stolen).min(with.most.max(h.stored));
        if p.health <= 0.0 {
            h.until = 0;
            h.gathering = None;
        }
        if steal {
            if now < h.ready && !p.rested {
                bar(host, p, format!("Steal Danmaku recharging: {}s", (h.ready - now).div_ceil(20)));
            } else {
                h.until = now + STEAL_TICKS;
                if p.game_mode != 1 {
                    h.ready = h.until + STEAL_REST;
                    hunger(host, p, STEAL_HUNGER);
                }
                sound(host, p, "minecraft:block.beacon.power_select", 1.4);
            }
        }
        if fire && h.gathering.is_none() {
            if h.stored == 0 {
                bar(host, p, "No stolen danmaku: cast Steal Danmaku first".to_owned());
            } else if !pay_levels(host, p, PURIFY_TENTHS, PURIFY_LEVELS) {
                bar(host, p, "Needs experience or VEXP".to_owned());
            } else {
                h.gathering = Some(0);
                sound(host, p, "minecraft:block.beacon.activate", 1.6);
            }
        }
        if let Some(ticks) = h.gathering {
            let ticks = ticks + 1;
            let share = (ticks as f32 / with.gather as f32).min(1.0);
            // Sneaking lets it go early.
            if share >= 1.0 || (p.sneaking && !h.sneaking) {
                let shape = shape_of(h.stored);
                let n = count(h.stored, share, with.more);
                let damage = DAMAGE * (1.0 + CHARGE_BONUS * share) * pe_boost(host, me);
                let look = angle(p.yaw, p.pitch);
                let from = V3::from_array(p.position) + v3(0.0, f64::from(p.eye_height), 0.0) + look * 0.8;
                crate::fire_now(&p.dimension, me, |f| purify(f, shape, n, from, look, damage));
                sound(host, p, "minecraft:entity.illusioner.cast_spell", 1.5);
                bar(host, p, format!("Purified: a {} of {n}", shape.name()));
                h.stored = 0;
                h.told = 0;
                h.gathering = None;
            } else {
                h.gathering = Some(ticks);
                bar(host, p, format!("Purifying {}: {}%", h.stored, (share * 100.0) as u32));
            }
        } else if h.until > now {
            if h.stored != h.told {
                sound(host, p, "minecraft:block.amethyst_block.chime", 1.4);
            }
            if h.stored != h.told || (h.until - now) % 20 == 0 {
                h.told = h.stored;
                let left = (h.until - now).div_ceil(20);
                bar(host, p, format!("Stealing danmaku: {} of {} held, {left}s", h.stored, with.most));
            }
        } else if h.until == now && now > 0 {
            bar(host, p, format!("Steal Danmaku over: {} held", h.stored));
        }
        h.sneaking = p.sneaking;
        let want = (h.until > now && h.stored < h.most).then(|| format!("{STEALING}{}", (h.radius * 10.0) as u32));
        for t in tags.iter().filter(|t| t.starts_with(STEALING) && want.as_ref() != Some(t)) {
            let _ = e.remove_tag(host, t);
        }
        if let Some(w) = want
            && !tags.iter().any(|t| *t == w)
        {
            let _ = e.add_tag(host, &w);
        }
        if let Ok(mut hers) = HERS.lock() {
            hers.insert(p.uuid, h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vec::Rng;

    fn at(x: f64, z: f64) -> V3 {
        v3(x, 0.0, z)
    }

    #[test]
    fn only_what_goes_past_her_is_stolen() {
        let her = V3::ZERO;
        assert!(passes(her, her, at(2.0, -1.0), at(2.0, 1.0), 3.0), "past her, near");
        assert!(!passes(her, her, at(2.0, -5.0), at(2.0, -3.0), 3.0), "still coming");
        assert!(!passes(her, her, at(2.0, 1.0), at(2.0, 3.0), 3.0), "already gone by");
        assert!(!passes(her, her, at(5.0, -1.0), at(5.0, 1.0), 3.0), "too far off");
        assert!(!passes(her, her, at(1.0, 0.0), at(1.0, 0.0), 3.0), "still");
        assert!(passes(at(0.0, -1.0), at(0.0, 1.0), at(2.0, 0.0), at(2.0, 0.0), 3.0), "she runs past it");
    }

    #[test]
    fn a_fast_shot_is_not_missed_and_is_taken_once() {
        let mut taken = 0;
        for i in -5..5 {
            let z = f64::from(i) * 7.0 + 3.0;
            taken += u32::from(passes(V3::ZERO, V3::ZERO, at(2.0, z), at(2.0, z + 7.0), 3.0));
        }
        assert_eq!(taken, 1);
    }

    #[test]
    fn more_stored_is_another_shape_and_every_shot_goes_out() {
        let shapes = [1, 8, 16, 28, 44].map(shape_of);
        assert_eq!(shapes, [Shape::Spear, Shape::Fan, Shape::Rings, Shape::Star, Shape::Lotus]);
        for (stored, shape) in [(1, Shape::Spear), (8, Shape::Fan), (16, Shape::Rings), (28, Shape::Star), (60, Shape::Lotus)] {
            for look in [angle(30.0, 10.0), v3(0.0, -1.0, 0.0)] {
                let (mut out, mut rng) = (Vec::new(), Rng::new(3));
                purify(&mut Fire { out: &mut out, rng: &mut rng }, shape, stored, V3::ZERO, look, 4.0);
                assert_eq!(out.len() as u32, stored);
                assert!(out.iter().all(|s| s.motion.length().is_finite() && s.motion.length() > 0.5));
                if shape != Shape::Lotus {
                    assert!(out.iter().all(|s| dot(s.motion, look) > 0.0), "{shape:?} goes where she looks");
                }
            }
        }
    }

    #[test]
    fn gathering_adds_half_and_an_awake_heart_doubles() {
        assert_eq!(count(20, 0.0, power(false).more), 20);
        assert_eq!(count(20, 1.0, power(false).more), 30);
        assert_eq!(count(20, 1.0, power(true).more), 40);
    }
}
