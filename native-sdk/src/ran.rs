//! Ran's Shikigami Card. The attack key sends four shikigami out of it that fan out and then run
//! down whatever is before her, each its own if there are enough; the use key one great one, slow
//! to turn, that bursts into a ring where it strikes.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use mod_api::{ServerHost, Text};

use crate::items::{color, cooled, sound};
use crate::sdk::{Caster, SpellHost};
use crate::shot::{Shot, form, shot_full};
use crate::vec::{V3, angle, v3};

pub const CARD: &str = "thkaguyamod:ran_shikigami_card";

const SEEKERS: usize = 4;
const SEEKER_DAMAGE: f32 = 4.0;
const SEEKER_LEVELS: f32 = 0.04;
const GREAT_DAMAGE: f32 = 9.0;
const GREAT_LEVELS: f32 = 0.08;
const BURST: usize = 12;
const BURST_DAMAGE: f32 = 3.0;
/// How near what it hunts the great one bursts, off its middle.
const NEAR: f64 = 1.8;
/// Ticks a seeker flies out before it turns.
const OUT: i32 = 4;
/// How far one looks for something else once what it hunted is gone, and how far off its way.
const SEES: f64 = 24.0;
const SEES_COS: f64 = 0.35;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Seeker,
    Great,
}

impl Kind {
    /// Degrees it turns in a tick at most.
    fn turn(self) -> f64 {
        match self {
            Kind::Seeker => 16.0,
            Kind::Great => 7.0,
        }
    }
}

struct Hunter {
    kind: Kind,
    owner: u32,
    target: Option<u32>,
    dimension: String,
    at: V3,
    seen: u64,
}

#[derive(Default)]
struct State {
    now: u64,
    out: HashMap<u32, Hunter>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

type Body = (u32, String, [[f64; 3]; 2]);

fn middle(b: &[[f64; 3]; 2]) -> V3 {
    (V3::from_array(b[0]) + V3::from_array(b[1])) * 0.5
}

fn dot(a: V3, b: V3) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// Whether one goes for a thing of `kind` by itself: no player, no one's doll, no animal.
fn prey(kind: &str) -> bool {
    kind != "minecraft:player" && kind != "minecraft:armor_stand" && !kind.starts_with("alice_dolls:") && !crate::passive(kind)
}

/// What can be hunted from `at` going `way`, the nearest to its way first.
fn before(bodies: &[Body], me: u32, at: V3, way: V3, range: f64, cos: f64) -> Vec<u32> {
    let mut all: Vec<(f64, u32)> = bodies
        .iter()
        .filter(|(id, kind, _)| *id != me && prey(kind))
        .filter_map(|(id, _, b)| {
            let to = middle(b) - at;
            let far = to.length();
            let along = dot(to, way) / far.max(1e-6);
            (far <= range && along >= cos).then_some((along, *id))
        })
        .collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().map(|a| a.1).collect()
}

/// `way` turned toward `want` by `most` degrees at most.
fn turned(way: V3, want: V3, most: f64) -> V3 {
    let along = dot(want, way);
    let most = most.to_radians();
    if along >= most.cos() {
        return want;
    }
    let mut across = want - way * along;
    if across.length() < 1e-6 {
        across = if way.y.abs() < 0.9 { v3(0.0, 1.0, 0.0) - way * way.y } else { v3(1.0, 0.0, 0.0) - way * way.x };
    }
    (way * most.cos() + across.normalize() * most.sin()).normalize()
}

fn pays(host: &mut dyn ServerHost, p: &Caster, levels: f32) -> bool {
    if p.game_mode == 1 {
        return true;
    }
    if crate::gun::pay(host, p, levels) {
        crate::seiga::hunger(host, p, 1);
        return true;
    }
    if cooled(p.uuid, "ran_xp", Duration::from_secs(2)) {
        host.action_bar(p.uuid, Text::literal("Needs experience or VEXP"));
    }
    false
}

fn hunt(p: &Caster, kind: Kind, ids: &[u32], prey: &[u32]) {
    let Ok(mut s) = STATE.lock() else { return };
    let seen = s.now;
    for (i, id) in ids.iter().enumerate() {
        let target = (!prey.is_empty()).then(|| prey[i % prey.len()]);
        s.out.insert(*id, Hunter { kind, owner: p.entity_id as u32, target, dimension: p.dimension.clone(), at: V3::from_array(p.position), seen });
    }
}

/// What she looks at, then what else is before her.
fn chosen(host: &mut dyn ServerHost, p: &Caster, eye: V3, look: V3) -> Vec<u32> {
    let first = crate::find_target(host, p).map(|t| t.0);
    let rest = before(&crate::bodies(host, &p.dimension), p.entity_id as u32, eye, look, 40.0, 0.75);
    first.into_iter().chain(rest.into_iter().filter(|id| Some(*id) != first)).collect()
}

/// The attack key.
pub fn seekers(host: &mut dyn ServerHost, p: &Caster) {
    if !cooled(p.uuid, "ran_seekers", Duration::from_millis(600)) || !pays(host, p, SEEKER_LEVELS) {
        return;
    }
    let look = angle(p.yaw, p.pitch);
    let eye = V3::from_array(p.position) + v3(0.0, f64::from(p.eye_height), 0.0);
    let prey = chosen(host, p, eye, look);
    let ids = crate::fire_now(&p.dimension, p.entity_id as u32, |f| {
        for i in 0..SEEKERS {
            let aside = (i as f32 - (SEEKERS - 1) as f32 / 2.0) * 26.0;
            let up = if i % 2 == 0 { 14.0 } else { 26.0 };
            let way = angle(p.yaw + aside, (p.pitch - up).max(-89.0));
            let d = shot_full(form::NEEDLE, if i % 2 == 0 { color::YELLOW } else { color::BLUE }, 0.4, SEEKER_DAMAGE, 0, 70, 0);
            f.shot(eye + way * 0.8, way, 0.0, 0.7, 1.3, 0.05, V3::ZERO, d);
        }
    });
    hunt(p, Kind::Seeker, &ids, &prey);
    sound(host, p, "minecraft:entity.fox.screech", 1.5);
}

/// The use key.
pub fn great(host: &mut dyn ServerHost, p: &Caster) {
    if !cooled(p.uuid, "ran_great", Duration::from_millis(1500)) || !pays(host, p, GREAT_LEVELS) {
        return;
    }
    let look = angle(p.yaw, p.pitch);
    let eye = V3::from_array(p.position) + v3(0.0, f64::from(p.eye_height), 0.0);
    let prey = chosen(host, p, eye, look);
    let ids = crate::fire_now(&p.dimension, p.entity_id as u32, |f| {
        let d = shot_full(form::BIG_LIGHT, color::YELLOW, 0.6, GREAT_DAMAGE, 0, 80, 0);
        f.shot(eye + look, look, 0.0, 0.45, 1.0, 0.03, V3::ZERO, d);
    });
    hunt(p, Kind::Great, &ids, &prey);
    sound(host, p, "minecraft:entity.blaze.shoot", 0.7);
}

/// Before the shots of a level move: hers turn after what they hunt.
pub fn guide(shots: &mut [Shot], bodies: &[Body]) {
    let Ok(mut state) = STATE.lock() else { return };
    if state.out.is_empty() {
        return;
    }
    let now = state.now;
    for s in shots {
        let Some(h) = state.out.get_mut(&s.id) else { continue };
        h.seen = now;
        h.at = s.pos;
        let speed = s.speed();
        // Nobody is counted yet in the tick a level's first shot is fired.
        if bodies.is_empty() || speed < 1e-6 || s.count < 1 || (h.kind == Kind::Seeker && s.count < OUT) {
            continue;
        }
        let way = s.motion * (1.0 / speed);
        let mut found = h.target.and_then(|t| bodies.iter().find(|b| b.0 == t));
        if found.is_none() {
            h.target = before(bodies, h.owner, s.pos, way, SEES, SEES_COS).first().copied();
            found = h.target.and_then(|t| bodies.iter().find(|b| b.0 == t));
        }
        let Some((_, _, b)) = found else { continue };
        let to = middle(b) - s.pos;
        let far = to.length();
        if h.kind == Kind::Great && far < NEAR {
            s.dead = true;
            continue;
        }
        if far < 1e-6 {
            continue;
        }
        let new = turned(way, to * (1.0 / far), h.kind.turn());
        if (new - way).length() > 0.002 {
            s.motion = new * speed;
            s.angle = new;
            s.dirty = true;
        }
    }
}

/// Each server tick: a great one that is gone, however it went, bursts where it was.
pub fn tick() {
    let gone: Vec<Hunter> = {
        let Ok(mut s) = STATE.lock() else { return };
        s.now += 1;
        let now = s.now;
        s.out.extract_if(|_, h| now > h.seen + 2).map(|(_, h)| h).collect()
    };
    for h in gone.into_iter().filter(|h| h.kind == Kind::Great) {
        crate::fire_now(&h.dimension, h.owner, |f| burst(f, h.at));
    }
}

fn burst(f: &mut crate::pattern::Fire<'_>, at: V3) {
    for i in 0..BURST {
        let way = angle(360.0 * i as f32 / BURST as f32, if i % 2 == 0 { -15.0 } else { 15.0 });
        let tint = if i % 2 == 0 { color::YELLOW } else { color::BLUE };
        let d = shot_full(form::SMALL, tint, 0.3, BURST_DAMAGE, 0, 25, 0);
        f.shot(at, way, 0.0, 0.5, 0.9, 0.03, V3::ZERO, d);
    }
}

pub fn forget() {
    if let Ok(mut s) = STATE.lock() {
        s.out.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::Fire;
    use crate::vec::Rng;

    fn body(id: u32, kind: &str, at: V3) -> Body {
        (id, kind.into(), [(at - v3(0.3, 0.9, 0.3)).array(), (at + v3(0.3, 0.9, 0.3)).array()])
    }

    fn fired(id: u32, way: V3, data: crate::shot::ShotData) -> Shot {
        let (mut out, mut rng) = (Vec::new(), Rng::new(3));
        Fire { out: &mut out, rng: &mut rng }.shot(V3::ZERO, way, 0.0, 0.7, 1.3, 0.05, V3::ZERO, data);
        let mut s = out.pop().unwrap();
        s.id = id;
        s
    }

    fn hunter(kind: Kind, target: Option<u32>) -> Hunter {
        Hunter { kind, owner: 1, target, dimension: String::new(), at: V3::ZERO, seen: 0 }
    }

    /// The nearest `s` comes to `at` while it flies.
    fn nearest(mut s: Shot, bodies: &[Body], at: V3) -> f64 {
        let mut near = f64::MAX;
        loop {
            let mut one = [s];
            guide(&mut one, bodies);
            [s] = one;
            if s.dead || !s.step() {
                return near.min((s.pos - at).length());
            }
            near = near.min((s.pos - at).length());
        }
    }

    #[test]
    fn they_run_down_what_they_hunt() {
        let at = v3(9.0, 3.0, 12.0);
        let all = [body(1, "minecraft:player", V3::ZERO), body(5, "minecraft:zombie", at), body(6, "minecraft:cow", v3(0.0, 0.0, 9.0))];
        let ahead = v3(0.0, 0.0, 1.0);
        STATE.lock().unwrap().out.insert(901, hunter(Kind::Seeker, Some(5)));
        STATE.lock().unwrap().out.insert(902, hunter(Kind::Seeker, None));
        STATE.lock().unwrap().out.insert(903, hunter(Kind::Great, Some(5)));
        let d = |f| shot_full(f, color::YELLOW, 0.4, 1.0, 0, 70, 0);
        assert!(nearest(fired(901, ahead, d(form::NEEDLE)), &all, at) < 0.9);
        assert!(nearest(fired(902, ahead, d(form::NEEDLE)), &all, at) < 0.9, "finds one by itself");
        assert!(nearest(fired(903, ahead, d(form::BIG_LIGHT)), &all, at) < NEAR);
        assert!(nearest(fired(904, ahead, d(form::NEEDLE)), &all, at) > 3.0, "others' fly on");
    }

    #[test]
    fn they_leave_her_and_the_harmless_be() {
        let all = [body(1, "minecraft:player", v3(0.0, 0.0, 2.0)), body(2, "minecraft:cow", v3(0.0, 0.0, 5.0)), body(3, "alice_dolls:doll", v3(0.0, 0.0, 6.0)), body(4, "minecraft:zombie", v3(2.0, 0.0, 6.0)), body(7, "minecraft:zombie", v3(0.0, 0.0, -6.0)), body(8, "minecraft:husk", v3(0.0, 0.0, 8.0))];
        assert_eq!(before(&all, 1, V3::ZERO, v3(0.0, 0.0, 1.0), 40.0, 0.75), vec![8, 4]);
    }
}
