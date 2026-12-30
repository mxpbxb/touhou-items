//! Wriggle's bugs. A few always keep her company, of whatever sort lives where she is. Some of them
//! come up and stop part of a hit, and are gone; when she herself hits something hard, some go and
//! sting it. Lunatic's Magic page asks for the two spells with their tags: [`GATHER_TAG`] calls more
//! of them, [`FIRE_TAG`] sends those she has as danmaku that poisons.
//!
//! No bug is an entity: [`crate::bugs`] draws them.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

use mod_api::{ActiveEffect, ServerHost, Text};

use crate::bugs::{self, Swarm};
use crate::items::sound;
use crate::sdk::{Caster, SpellHost};
use crate::seiga::{has_tag, hunger, pay_levels, pe_boost};
use crate::shot::{form, shot_full};
use crate::vec::{Rng, V3, angle, v3};

pub const GATHER_TAG: &str = "thkaguyamod.wriggle_gather";
pub const FIRE_TAG: &str = "thkaguyamod.wriggle_fire";
const HER_TAG: &str = "lunatic.character.Wriggle_Nightbug";
const ALL_TAG: &str = "lunatic.all_characters";
/// Lent her passives, or one of her spells, by an operator's command.
const LENT_TAGS: [&str; 3] = ["lunatic.passive.wriggle_nightbug", "lunatic.lent_spell.gather_bugs", "lunatic.lent_spell.night_bug_storm"];

/// Those that come of themselves, and how often one does.
const COMPANY: usize = 3;
const COMES: u64 = 8 * 20;
/// The most she can have about her, and what a call brings.
pub const MOST: usize = 24;
pub const CALLED: usize = 6;

/// How often they stop a hit, how much of it each stops, and the ticks until they may again.
const STOPS: f32 = 0.30;
const EACH_STOPS: f32 = 4.0;
const STOP_REST: u64 = 10;
/// A hit of hers has to do more than this for them to join in: not a fist's.
pub const HARD: f32 = 3.0;
const STING_REST: u64 = 30;
/// Poison a sting, in ticks: one of danmaku's, or for each bug that goes.
const POISON: i32 = 3 * 20;
const DIVE: u64 = 16;

/// Half a level, or one of VEXP first, and a food point.
const GATHER_TENTHS: u32 = 10;
const GATHER_LEVELS: f32 = 0.5;
const GATHER_HUNGER: i32 = 8;
const GATHER_REST: u64 = 2 * 20;
const FIRE_TENTHS: u32 = 5;
const FIRE_LEVELS: f32 = 0.25;
const FIRE_REST: u64 = 20;
const VOLLEY: usize = 8;
const BUG_DAMAGE: f32 = 4.0;
const TRAIL_DAMAGE: f32 = 2.0;

struct Bugs {
    me: u32,
    dimension: String,
    kinds: Vec<u8>,
    natives: &'static [u8],
    next: u64,
    stop_at: u64,
    sting_at: u64,
    dives: Vec<(u8, u32, u64)>,
}

struct State {
    now: u64,
    rng: Rng,
    by: HashMap<u128, Bugs>,
    hers: HashMap<u32, u128>,
    ready: HashMap<(u128, bool), u64>,
    /// Whom to sting, and for how many ticks of poison.
    stings: Vec<(u32, i32)>,
    /// Where bugs stopped a hit since the last tick.
    stopped: Vec<u128>,
    ours: HashSet<u32>,
}

impl State {
    fn new() -> State {
        State {
            now: 0,
            rng: Rng::new(0x3B06),
            by: HashMap::new(),
            hers: HashMap::new(),
            ready: HashMap::new(),
            stings: Vec::new(),
            stopped: Vec::new(),
            ours: HashSet::new(),
        }
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::new()));
static TOLD: LazyLock<Mutex<HashMap<u128, Vec<u8>>>> = LazyLock::new(Default::default);

/// What lives in `biome`, by day or night.
pub fn natives(dimension: &str, biome: &str, night: bool) -> &'static [u8] {
    use bugs::*;
    let b = biome.rsplit(':').next().unwrap_or(biome);
    let any = |of: &[&str]| of.iter().any(|w| b.contains(w));
    if dimension == "minecraft:the_end" {
        &[END_BEE, GOZORA_AZURE]
    } else if dimension == "minecraft:the_nether" {
        &[FIRE_BEETLE, SINISTER_BEE, ATLAS_MOTH, POSTMAN]
    } else if any(&["lush_caves"]) {
        &[FIREFLY, EMERALD_PEACOCK, TROPICAL_BEE, FIREFLY]
    } else if any(&["deep_dark", "caves"]) {
        &[GRUB, FIREFLY]
    } else if any(&["swamp"]) {
        if night { &[FIREFLY] } else { &[FIREFLY, EMERALD_PEACOCK, CICADA] }
    } else if any(&["jungle"]) {
        if night { &[FIREFLY, ATLAS_MOTH] } else { &[BLUE_MORPHO, POSTMAN, TROPICAL_BEE, EMERALD_PEACOCK, CICADA, CATERPILLAR] }
    } else if any(&["desert", "badlands", "savanna"]) {
        if night { &[BRIMSTONE_MOTH, ATLAS_MOTH] } else { &[MONARCH, CITRUS_SWALLOW] }
    } else if any(&["snow", "frozen", "ice", "jagged", "grove"]) && !any(&["cherry"]) {
        &[ICY_BEE, CABBAGE_WHITE, GOZORA_AZURE]
    } else if any(&["ocean", "beach", "shore", "river", "stony", "windswept"]) {
        if night { &[FIREFLY, BRIMSTONE_MOTH] } else { &[GOZORA_AZURE, CABBAGE_WHITE] }
    } else if any(&["pale_garden"]) {
        &[ATLAS_MOTH, SPECKLED_WOOD]
    } else if any(&["forest", "taiga"]) && !any(&["flower"]) {
        if night { &[FIREFLY, FIREFLY, BRIMSTONE_MOTH] } else { &[SPECKLED_WOOD, BEE, CICADA, CITRUS_SWALLOW, CATERPILLAR] }
    } else if night {
        &[FIREFLY, BRIMSTONE_MOTH]
    } else {
        // Plains, meadows, flower forests, cherry groves, and what no list knows.
        &[BEE, MONARCH, CABBAGE_WHITE, BEE]
    }
}

fn pick(rng: &mut Rng, from: &[u8]) -> u8 {
    from[rng.int(from.len().max(1) as u32) as usize % from.len().max(1)]
}

/// How many bugs a hit of `amount` takes to stop, of `have`, and what is left of it.
pub fn stop(amount: f32, have: usize) -> (usize, f32) {
    let n = ((amount / EACH_STOPS).ceil().max(1.0) as usize).min(3).min(have);
    (n, (amount - EACH_STOPS * n as f32).max(0.0))
}

/// A hit of `amount` on `victim`: what is left of it once her bugs have had a say.
pub fn guarded(victim: u32, causing: i32, kind: &str, amount: f32) -> f32 {
    if causing <= 0 || causing as u32 == victim || amount <= 0.0 || matches!(kind, "minecraft:generic_kill" | "minecraft:out_of_world") {
        return amount;
    }
    let Ok(mut s) = STATE.lock() else { return amount };
    let s = &mut *s;
    let Some(uuid) = s.hers.get(&victim).copied() else { return amount };
    let Some(b) = s.by.get_mut(&uuid) else { return amount };
    if b.kinds.is_empty() || s.now < b.stop_at {
        return amount;
    }
    b.stop_at = s.now + STOP_REST;
    if s.rng.float() >= STOPS {
        return amount;
    }
    let (n, left) = stop(amount, b.kinds.len());
    b.kinds.truncate(b.kinds.len() - n);
    let last = b.kinds.len();
    b.dives.retain(|d| usize::from(d.0) < last);
    b.next = b.next.max(s.now + COMES);
    s.stopped.push(uuid);
    left
}

/// She hit `victim` for `amount`: some of them go and sting it.
pub fn struck(causing: i32, victim: u32, amount: f32) {
    if causing <= 0 || causing as u32 == victim || amount <= HARD {
        return;
    }
    let Ok(mut s) = STATE.lock() else { return };
    let s = &mut *s;
    let Some(uuid) = s.hers.get(&(causing as u32)).copied() else { return };
    let Some(b) = s.by.get_mut(&uuid) else { return };
    if b.kinds.is_empty() || s.now < b.sting_at {
        return;
    }
    b.sting_at = s.now + STING_REST;
    let n = (1 + s.rng.int(3) as usize).min(b.kinds.len());
    let first = s.rng.int(b.kinds.len() as u32) as usize;
    b.dives = (0..n).map(|i| (((first + i) % b.kinds.len()) as u8, victim, s.now + DIVE)).collect();
    s.stings.push((victim, POISON * n as i32));
}

/// A shot of hers landed.
pub fn hit(shot: u32, victim: u32) {
    if let Ok(mut s) = STATE.lock()
        && s.ours.contains(&shot)
    {
        s.stings.push((victim, POISON));
    }
}

fn poison(host: &mut dyn ServerHost, victim: u32, ticks: i32) {
    let Some(living) = host.entity(victim).and_then(|e| host.living(e)) else { return };
    if living.health(host).is_some_and(|h| h > 0.0)
        && let Some(key) = host.effect_key("minecraft:poison")
    {
        living.add_effect(host, &ActiveEffect::new(key, ticks, 0, false, true, true));
    }
}

/// Whether the spell must still wait: then she is told.
fn waits(host: &mut dyn ServerHost, p: &Caster, gather: bool, now: u64) -> bool {
    let ready = STATE.lock().ok().and_then(|s| s.ready.get(&(p.uuid, gather)).copied()).unwrap_or(0);
    let wait = p.game_mode != 1 && !p.rested && now < ready;
    if wait {
        let name = if gather { "Gather Bugs" } else { "Night Bug Storm" };
        host.action_bar(p.uuid, Text::literal(format!("{name} recharging: {}s", (ready - now).div_ceil(20))));
    }
    wait
}

fn rest(p: &Caster, gather: bool, until: u64) {
    if let Ok(mut s) = STATE.lock() {
        s.ready.insert((p.uuid, gather), until);
    }
}

fn count(p: &Caster) -> usize {
    STATE.lock().ok().and_then(|s| s.by.get(&p.uuid).map(|b| b.kinds.len())).unwrap_or(0)
}

fn gather(host: &mut dyn ServerHost, p: &Caster, now: u64) {
    if waits(host, p, true, now) {
        return;
    }
    if count(p) >= MOST {
        host.action_bar(p.uuid, Text::literal(format!("All {MOST} bugs you can have are here")));
        return;
    }
    if !pay_levels(host, p, GATHER_TENTHS, GATHER_LEVELS) {
        host.action_bar(p.uuid, Text::literal("Needs experience or VEXP"));
        return;
    }
    if p.game_mode != 1 {
        hunger(host, p, GATHER_HUNGER);
    }
    if let Ok(mut s) = STATE.lock() {
        let s = &mut *s;
        if let Some(b) = s.by.get_mut(&p.uuid) {
            for _ in 0..CALLED.min(MOST.saturating_sub(b.kinds.len())) {
                b.kinds.push(pick(&mut s.rng, b.natives));
            }
        }
    }
    rest(p, true, now + GATHER_REST);
    sound(host, p, "minecraft:block.beehive.exit", 1.1);
    host.action_bar(p.uuid, Text::literal(format!("Bugs: {} of {MOST}", count(p))));
}

fn fire(host: &mut dyn ServerHost, p: &Caster, now: u64) {
    if waits(host, p, false, now) {
        return;
    }
    if count(p) == 0 {
        host.action_bar(p.uuid, Text::literal("No bugs to send: gather some first"));
        return;
    }
    if !pay_levels(host, p, FIRE_TENTHS, FIRE_LEVELS) {
        host.action_bar(p.uuid, Text::literal("Needs experience or VEXP"));
        return;
    }
    let me = p.entity_id as u32;
    let boost = pe_boost(host, me);
    let sent = STATE
        .lock()
        .ok()
        .and_then(|mut s| {
            let b = s.by.get_mut(&p.uuid)?;
            let keep = b.kinds.len().saturating_sub(VOLLEY);
            b.dives.retain(|d| usize::from(d.0) < keep);
            Some(b.kinds.split_off(keep))
        })
        .unwrap_or_default();
    let from = V3::from_array(p.position) + v3(0.0, f64::from(p.eye_height) - 0.1, 0.0) + angle(p.yaw, p.pitch) * 0.8;
    let n = sent.len() as f32;
    let ids = crate::fire_now(&p.dimension, me, |f| {
        for (i, kind) in sent.iter().enumerate() {
            let aside = (i as f32 - (n - 1.0) / 2.0) * 7.0;
            let up = (f.rng.float() - 0.5) * 10.0;
            let way = angle(p.yaw + aside, (p.pitch + up).clamp(-90.0, 90.0));
            let delay = (i as i32 % 4) * 2;
            let bug = shot_full(form::BUG + *kind / 16, *kind % 16, 0.5, BUG_DAMAGE * boost, delay, delay + 50, 0);
            f.shot(from, way, 0.0, 0.9, 1.4, 0.03, V3::ZERO, bug);
            for k in 1..=2 {
                let trail = shot_full(form::SMALL, crate::items::color::GREEN, 0.2, TRAIL_DAMAGE * boost, delay + 2 * k, delay + 45, 0);
                let off = angle(p.yaw + aside + (f.rng.float() - 0.5) * 8.0, (p.pitch + up).clamp(-90.0, 90.0));
                f.shot(from, off, 0.0, 0.8, 1.2, 0.03, V3::ZERO, trail);
            }
        }
    });
    if let Ok(mut s) = STATE.lock() {
        if s.ours.len() > 4096 {
            s.ours.clear();
        }
        s.ours.extend(ids);
    }
    rest(p, false, now + FIRE_REST);
    sound(host, p, "minecraft:entity.bee.loop_aggressive", 1.4);
    host.action_bar(p.uuid, Text::literal(format!("Bugs: {} of {MOST}", count(p))));
}

/// Each server tick.
pub fn tick(host: &mut dyn ServerHost) {
    let casters = host.casters();
    let now = {
        let Ok(mut s) = STATE.lock() else { return };
        s.now += 1;
        s.now
    };
    for p in &casters {
        let me = p.entity_id as u32;
        let tags = host.entity(me).and_then(|e| e.tags(host)).unwrap_or_default();
        let on = |tag: &str| tags.iter().any(|t| t == tag);
        let hers = on(HER_TAG) || on(ALL_TAG) || LENT_TAGS.iter().any(|t| on(t));
        let (asked, fired) = (on(GATHER_TAG), on(FIRE_TAG));
        if !hers || p.health <= 0.0 || p.game_mode == 3 {
            if let Ok(mut s) = STATE.lock() {
                s.by.remove(&p.uuid);
            }
        } else {
            let known = STATE.lock().is_ok_and(|s| s.by.get(&p.uuid).is_some_and(|b| b.me == me && b.dimension == p.dimension));
            let look = !known || (now + u64::from(me)) % 40 == 0;
            let live = look.then(|| {
                let at = p.position.map(|v| v.floor() as i32);
                let level = host.level(&p.dimension);
                let biome = level.and_then(|l| l.biome_at(host, at)).unwrap_or_default();
                let night = level.and_then(|l| l.day_time(host)).is_some_and(|t| t.rem_euclid(24000) >= 13000);
                natives(&p.dimension, &biome, night)
            });
            let Ok(mut s) = STATE.lock() else { return };
            let s = &mut *s;
            let b = s.by.entry(p.uuid).or_insert_with(|| Bugs {
                me,
                dimension: String::new(),
                kinds: Vec::new(),
                natives: &[bugs::FIREFLY],
                next: now + 20,
                stop_at: 0,
                sting_at: 0,
                dives: Vec::new(),
            });
            b.me = me;
            if b.dimension != p.dimension {
                b.dimension = p.dimension.clone();
            }
            if let Some(live) = live {
                b.natives = live;
                // A stranger here goes home, and one that lives here comes.
                if let Some(i) = b.kinds.iter().position(|k| !live.contains(k)) {
                    b.kinds[i] = pick(&mut s.rng, live);
                }
            }
            if b.kinds.len() >= COMPANY {
                b.next = now + COMES;
            } else if now >= b.next {
                b.kinds.push(pick(&mut s.rng, b.natives));
                b.next = now + COMES;
            }
            b.dives.retain(|d| now < d.2);
        }
        for (tag, asked) in [(GATHER_TAG, asked), (FIRE_TAG, fired)] {
            if asked && let Some(e) = host.entity(me) {
                let _ = e.remove_tag(host, tag);
            }
        }
        if hers && asked {
            gather(host, p, now);
        }
        if hers && fired {
            fire(host, p, now);
        }
    }
    let (stings, stopped, swarms) = {
        let Ok(mut s) = STATE.lock() else { return };
        s.by.retain(|id, _| casters.iter().any(|p| p.uuid == *id));
        s.hers = s.by.iter().map(|(id, b)| (b.me, *id)).collect();
        let mut swarms: Vec<(String, Swarm)> = s
            .by
            .values()
            .map(|b| {
                let dives = b.dives.iter().map(|d| (d.0, d.1)).collect();
                (b.dimension.clone(), Swarm { owner: b.me, kinds: b.kinds.clone(), dives })
            })
            .collect();
        swarms.sort_by_key(|w| w.1.owner);
        (std::mem::take(&mut s.stings), std::mem::take(&mut s.stopped), swarms)
    };
    for (victim, ticks) in stings {
        poison(host, victim, ticks);
    }
    for id in stopped {
        if let Some(p) = casters.iter().find(|p| p.uuid == id) {
            sound(host, p, "minecraft:entity.bee.hurt", 1.3);
        }
    }
    tell(host, &casters, &swarms);
}

/// Tells each player of the swarms in their dimension, when those change.
fn tell(host: &mut dyn ServerHost, casters: &[Caster], swarms: &[(String, Swarm)]) {
    if swarms.is_empty() && TOLD.lock().is_ok_and(|t| t.values().all(Vec::is_empty)) {
        return;
    }
    if let Ok(mut t) = TOLD.lock() {
        t.retain(|id, _| casters.iter().any(|p| p.uuid == *id));
    }
    for p in host.players().server_players() {
        let Some(c) = casters.iter().find(|c| c.uuid == p.uuid()) else { continue };
        let here: Vec<Swarm> = swarms.iter().filter(|(d, _)| *d == c.dimension).map(|(_, s)| s.clone()).collect();
        let bytes = bugs::encode(&here);
        if TOLD.lock().is_ok_and(|t| t.get(&p.uuid()).map_or(!bytes.is_empty(), |b| *b != bytes)) {
            let _ = p.send_payload(host, &mod_api::PayloadId(bugs::PAYLOAD.into()), mod_api::PayloadBytes(bytes.clone()));
            if let Ok(mut t) = TOLD.lock() {
                t.insert(p.uuid(), bytes);
            }
        }
    }
}

pub fn forget() {
    if let Ok(mut s) = STATE.lock() {
        *s = State::new();
    }
    if let Ok(mut t) = TOLD.lock() {
        t.clear();
    }
    bugs::clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_bug_stops_a_share_and_never_more_than_three() {
        assert_eq!(stop(3.0, 24), (1, 0.0));
        assert_eq!(stop(6.0, 24), (2, 0.0));
        assert_eq!(stop(30.0, 24), (3, 18.0));
        assert_eq!(stop(30.0, 1), (1, 26.0));
    }

    #[test]
    fn every_biome_has_bugs_and_the_right_ones() {
        let over = "minecraft:overworld";
        for biome in ["minecraft:plains", "minecraft:swamp", "minecraft:jungle", "minecraft:snowy_plains", "minecraft:cherry_grove", "x:odd", ""] {
            for night in [false, true] {
                let n = natives(over, biome, night);
                assert!(!n.is_empty() && !n.contains(&8) && !n.contains(&9) && n.iter().all(|k| *k <= bugs::END_BEE));
            }
        }
        assert_eq!(natives(over, "minecraft:swamp", true), &[bugs::FIREFLY]);
        assert!(natives(over, "minecraft:meadow", false).contains(&bugs::BEE));
        assert!(natives(over, "minecraft:deep_dark", false).contains(&bugs::GRUB));
        assert!(natives("minecraft:the_end", "minecraft:the_end", false).contains(&bugs::END_BEE));
    }

    #[test]
    fn they_join_a_hard_hit_of_hers_only() {
        let bug = |me| Bugs { me, dimension: String::new(), kinds: vec![1; 3], natives: &[1], next: 0, stop_at: 0, sting_at: 0, dives: vec![] };
        {
            let mut s = STATE.lock().unwrap();
            s.by.insert(5, bug(66_001));
            s.hers.insert(66_001, 5);
        }
        struck(66_001, 7, 1.0);
        struck(66_002, 7, 9.0);
        assert!(STATE.lock().unwrap().stings.is_empty());
        struck(66_001, 7, 6.0);
        struck(66_001, 7, 6.0);
        let s = STATE.lock().unwrap();
        assert_eq!(s.stings.len(), 1);
        assert!((1..=3).contains(&s.by[&5].dives.len()));
        // What isn't hers is hurt as ever.
        drop(s);
        assert_eq!(guarded(66_009, 7, "minecraft:mob_attack", 5.0), 5.0);
    }
}
