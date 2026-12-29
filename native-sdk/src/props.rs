//! What the server tells every client to draw that is neither shot nor entity: Murasa's anchor on
//! its chain, Yuyuko's cherry tree, Nitori's summoned cells, and
//! Youmu's phantom half. The tree is only drawn: no block of the world is touched.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::{ClientHost, Identifier, LightCoords, LightLayer, ModelInstance, ModelRef, Overlay, ServerHost, WorldDepth, WorldDrawContext, WorldLine};

use crate::rt::cross;
use crate::sdk::SpellHost;
use crate::vec::{V3, v3};

pub const PAYLOAD: &str = "thkaguyamod_native:props";
const ANCHOR_MODEL: &str = "thkaguyamod:item/murasa_anchor";
const LOG_MODEL: &str = "minecraft:block/cherry_log";
const LEAF_MODEL: &str = "minecraft:block/cherry_leaves";
const CELL_MODEL: &str = "thkaguyamod:block/orange_kappa_cell";
pub const MODELS: [&str; 4] = [ANCHOR_MODEL, LOG_MODEL, LEAF_MODEL, CELL_MODEL];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drawn {
    Anchor { owner: u32, at: V3, way: V3 },
    /// Its trunk stands on the block at `at`.
    Tree { owner: u32, at: V3 },
    /// `beam`: from it to what its laser strikes now, or nothing.
    Cell { owner: u32, at: V3, beam: V3 },
    /// `way`: how it flew this tick.
    Ghost { owner: u32, at: V3, way: V3 },
}

fn encode(what: &[Drawn]) -> Vec<u8> {
    let mut out = Vec::new();
    for d in what {
        let (kind, owner, at, way) = match *d {
            Drawn::Anchor { owner, at, way } => (1u8, owner, at, way),
            Drawn::Tree { owner, at } => (2, owner, at, V3::ZERO),
            Drawn::Cell { owner, at, beam } => (3, owner, at, beam),
            Drawn::Ghost { owner, at, way } => (4, owner, at, way),
        };
        out.push(kind);
        out.extend(owner.to_le_bytes());
        for v in at.array() {
            out.extend(v.to_le_bytes());
        }
        for v in way.array() {
            out.extend((v as f32).to_le_bytes());
        }
    }
    out
}

const RECORD: usize = 1 + 4 + 24 + 12;

fn decode(bytes: &[u8]) -> Option<Vec<Drawn>> {
    if bytes.len() % RECORD != 0 || bytes.len() > RECORD * 512 {
        return None;
    }
    bytes
        .chunks_exact(RECORD)
        .map(|r| {
            let owner = u32::from_le_bytes(r[1..5].try_into().ok()?);
            let f = |i: usize| Some(f64::from_le_bytes(r[5 + 8 * i..13 + 8 * i].try_into().ok()?));
            let g = |i: usize| Some(f64::from(f32::from_le_bytes(r[29 + 4 * i..33 + 4 * i].try_into().ok()?)));
            let (at, way) = (v3(f(0)?, f(1)?, f(2)?), v3(g(0)?, g(1)?, g(2)?));
            if !at.array().iter().chain(&way.array()).all(|v| v.is_finite()) {
                return None;
            }
            match r[0] {
                1 => Some(Drawn::Anchor { owner, at, way }),
                2 => Some(Drawn::Tree { owner, at }),
                3 => Some(Drawn::Cell { owner, at, beam: way }),
                4 => Some(Drawn::Ghost { owner, at, way }),
                _ => None,
            }
        })
        .collect()
}

/// What each player was last told.
static TOLD: LazyLock<Mutex<HashMap<u128, Vec<u8>>>> = LazyLock::new(Default::default);

/// Tells each player what stands in their dimension, when that changes.
pub fn tell(host: &mut dyn ServerHost, drawn: &[(String, Drawn)]) {
    let quiet = drawn.is_empty() && TOLD.lock().is_ok_and(|t| t.values().all(Vec::is_empty));
    if quiet {
        return;
    }
    let players = host.players().server_players();
    let casters = host.casters();
    if let Ok(mut t) = TOLD.lock() {
        t.retain(|id, _| players.iter().any(|p| p.uuid() == *id));
    }
    for p in players {
        let Some(dimension) = casters.iter().find(|c| c.uuid == p.uuid()).map(|c| c.dimension.clone()) else { continue };
        let here: Vec<Drawn> = drawn.iter().filter(|(d, _)| *d == dimension).map(|(_, w)| *w).collect();
        let bytes = encode(&here);
        let news = TOLD.lock().is_ok_and(|t| t.get(&p.uuid()).map_or(!bytes.is_empty(), |b| *b != bytes));
        if news {
            let _ = p.send_payload(host, &mod_api::PayloadId(PAYLOAD.into()), mod_api::PayloadBytes(bytes.clone()));
            if let Ok(mut t) = TOLD.lock() {
                t.insert(p.uuid(), bytes);
            }
        }
    }
}

pub fn forget() {
    if let Ok(mut t) = TOLD.lock() {
        t.clear();
    }
    clear();
}

// ---- On the client ----

struct Seen {
    owner: u32,
    was: V3,
    at: V3,
    way: V3,
    hand: Option<(V3, V3)>,
}

#[derive(Default)]
struct Eyes {
    news: Option<Vec<Drawn>>,
    anchors: Vec<Seen>,
    trees: Vec<V3>,
    cells: Vec<Seen>,
    ghosts: Vec<Seen>,
    turned: f32,
    models: HashMap<&'static str, ModelRef>,
}

static EYES: LazyLock<Mutex<Eyes>> = LazyLock::new(Default::default);

pub fn receive(bytes: &[u8]) {
    if let (Some(d), Ok(mut e)) = (decode(bytes), EYES.lock()) {
        e.news = Some(d);
    }
}

pub fn clear() {
    if let Ok(mut e) = EYES.lock() {
        e.news = None;
        e.anchors.clear();
        e.trees.clear();
        e.cells.clear();
        e.ghosts.clear();
    }
}

pub fn baked(host: &dyn ClientHost) {
    let Ok(mut e) = EYES.lock() else { return };
    e.models.clear();
    for id in MODELS {
        if let Some(name) = Identifier::parse_namespaced(id)
            && let Ok(model) = host.render_assets().model(&name)
        {
            e.models.insert(id, model);
        }
    }
}

pub fn client_tick(host: &dyn ClientHost) {
    let Ok(mut e) = EYES.lock() else { return };
    e.turned = (e.turned + 0.06) % std::f32::consts::TAU;
    for a in &mut e.anchors {
        a.was = a.at;
    }
    for c in &mut e.cells {
        c.was = c.at;
    }
    for g in &mut e.ghosts {
        g.was = g.at;
    }
    if let Some(news) = e.news.take() {
        let old = std::mem::take(&mut e.anchors);
        let cells = std::mem::take(&mut e.cells);
        let ghosts = std::mem::take(&mut e.ghosts);
        e.trees.clear();
        for d in news {
            match d {
                Drawn::Anchor { owner, at, way } => {
                    let before = old.iter().find(|o| o.owner == owner);
                    e.anchors.push(Seen { owner, was: before.map_or(at, |o| o.at), at, way, hand: before.and_then(|o| o.hand) });
                }
                Drawn::Tree { at, .. } => e.trees.push(at),
                Drawn::Cell { owner, at, beam } => {
                    let was = cells.iter().find(|o| o.owner == owner).map_or(at, |o| o.at);
                    e.cells.push(Seen { owner, was, at, way: beam, hand: None });
                }
                Drawn::Ghost { owner, at, way } => {
                    let was = ghosts.iter().find(|o| o.owner == owner).map_or(at, |o| o.at);
                    e.ghosts.push(Seen { owner, was, at, way, hand: None });
                }
            }
        }
    }
    for a in &mut e.anchors {
        let now = host.entity(a.owner).and_then(|p| {
            let at = V3::from_array(p.position(host)?);
            let yaw = f64::from(p.rotation(host)?[0]).to_radians();
            let up = p.eye_height(host).unwrap_or(1.5) * 0.65;
            // Her right hand, a little ahead of her.
            Some(at + v3(-yaw.cos() * 0.35 - yaw.sin() * 0.3, up, -yaw.sin() * 0.35 + yaw.cos() * 0.3))
        });
        a.hand = now.map(|n| (a.hand.map_or(n, |h| h.1), n));
    }
}

const SCALE: f64 = 0.7;
/// The model's middle line, and how far up it the point at `at` is, in blocks of its own.
const PIVOT: V3 = V3 { x: 0.5, y: 0.2, z: 0.9375 };
const RING: f64 = 1.5;

/// The anchor's turn: its crown goes the way it was thrown, its ring trails.
fn turn(way: V3) -> [f32; 12] {
    let y = if way.length() > 1e-6 { -way.normalize() } else { v3(0.0, 1.0, 0.0) };
    let aside = if y.y.abs() < 0.95 { v3(0.0, 1.0, 0.0) } else { v3(1.0, 0.0, 0.0) };
    let x = cross(aside, y).normalize();
    let z = cross(x, y);
    let row = |a: f64, b: f64, c: f64| {
        let t = -(a * PIVOT.x + b * PIVOT.y + c * PIVOT.z) * SCALE;
        [(a * SCALE) as f32, (b * SCALE) as f32, (c * SCALE) as f32, t as f32]
    };
    let mut out = [0.0; 12];
    for (i, r) in [row(x.x, y.x, z.x), row(x.y, y.y, z.y), row(x.z, y.z, z.z)].into_iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&r);
    }
    out
}

/// Half a block's cube about its middle, turned by `a`.
fn spun(a: f32) -> [f32; 12] {
    let (s, c) = (a.sin() * CUBE, a.cos() * CUBE);
    [c, 0.0, s, -(c + s) * 0.5, 0.0, CUBE, 0.0, -CUBE * 0.5, -s, 0.0, c, (s - c) * 0.5]
}

const CUBE: f32 = 0.5;

fn light(host: &dyn ClientHost, at: V3) -> LightCoords {
    let pos = [at.x.floor() as i32, at.y.floor() as i32, at.z.floor() as i32];
    let level = host.local_player().and_then(|p| p.entity().level(host));
    let one = |layer| level.and_then(|l| l.brightness(host, layer, pos)).unwrap_or(15).clamp(0, 15) as u8;
    let mut c = LightCoords::FULL_BRIGHT;
    c.block = one(LightLayer::Block);
    c.sky = one(LightLayer::Sky);
    c
}

/// The tree's logs and leaves, as block offsets from its foot.
pub fn tree() -> (Vec<[i32; 3]>, Vec<[i32; 3]>) {
    let mut logs: Vec<[i32; 3]> = (0..8).map(|y| [0, y, 0]).collect();
    // Four boughs, each up and out.
    for (x, z) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        logs.extend([[x, 5, z], [2 * x, 6, 2 * z], [3 * x, 7, 3 * z]]);
    }
    let mut leaves = Vec::new();
    for x in -5i32..=5 {
        for y in 5i32..=11 {
            for z in -5i32..=5 {
                let r = ((x * x + z * z) as f64 / 27.0 + ((y - 7) * (y - 7)) as f64 / if y < 7 { 5.0 } else { 14.0 }).sqrt();
                // Only the outside: what is inside is never seen.
                if (0.72..=1.0).contains(&r) && !logs.contains(&[x, y, z]) {
                    leaves.push([x, y, z]);
                }
            }
        }
    }
    (logs, leaves)
}

static TREE: LazyLock<(Vec<[i32; 3]>, Vec<[i32; 3]>)> = LazyLock::new(tree);

/// Where each phantom half is now, and the way it flies.
pub fn ghosts(partial: f32) -> Vec<(V3, V3)> {
    EYES.lock().map(|e| e.ghosts.iter().map(|g| (g.was.lerp(g.at, f64::from(partial)), g.way)).collect()).unwrap_or_default()
}

pub fn draw(host: &dyn ClientHost, out: &mut dyn WorldDrawContext, partial: f32) {
    let Ok(e) = EYES.lock() else { return };
    let part = f64::from(partial);
    for a in &e.anchors {
        let at = a.was.lerp(a.at, part);
        if let Some(model) = e.models.get(ANCHOR_MODEL) {
            let one = ModelInstance::new(at.array(), turn(a.way), 0xFFFF_FFFF, light(host, at), Overlay::NONE);
            let _ = out.draw_model_instances(*model, &[one]);
        }
        let Some((was, now)) = a.hand else { continue };
        let (from, to) = (was.lerp(now, part), at - a.way * ((RING - PIVOT.y) * SCALE));
        let sag = (24.0 - (to - from).length()).clamp(0.0, 12.0) * 0.06;
        let point = |i: u32| {
            let t = f64::from(i) / 32.0;
            from + (to - from) * t - v3(0.0, 4.0 * sag * t * (1.0 - t), 0.0)
        };
        let links: Vec<WorldLine> = (0..32)
            .map(|i| WorldLine::new(point(i).array(), point(i + 1).array(), if i % 2 == 0 { 0xFF6E_7480 } else { 0xFF3A_3E47 }, 4.0, WorldDepth::Tested))
            .collect();
        let _ = out.lines(&links);
    }
    for c in &e.cells {
        let at = c.was.lerp(c.at, part);
        if let Some(model) = e.models.get(CELL_MODEL) {
            let one = ModelInstance::new(at.array(), spun(e.turned + 0.06 * partial), 0xFFFF_FFFF, LightCoords::FULL_BRIGHT, Overlay::NONE);
            let _ = out.draw_model_instances(*model, &[one]);
        }
        if c.way.length() > 1e-3 {
            // A wide orange beam with a bright heart, on what it strikes even as the cell moves.
            let to = (c.at + c.way).array();
            let _ = out.lines(&[
                WorldLine::new(at.array(), to, 0xFFFF_8C1A, 9.0, WorldDepth::Tested),
                WorldLine::new(at.array(), to, 0xFFFF_F0C0, 3.0, WorldDepth::Tested),
            ]);
        }
    }
    for at in &e.trees {
        let shade = light(host, *at + v3(0.0, 12.0, 0.0));
        for (id, blocks) in [(LOG_MODEL, &TREE.0), (LEAF_MODEL, &TREE.1)] {
            let Some(model) = e.models.get(id) else { continue };
            let all: Vec<ModelInstance> = blocks
                .iter()
                .map(|b| {
                    let mut one = ModelInstance::at((*at + v3(f64::from(b[0]), f64::from(b[1]), f64::from(b[2]))).array(), 0xFFFF_FFFF);
                    one.light = shade;
                    one
                })
                .collect();
            let _ = out.draw_model_instances(*model, &all);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_told_is_what_is_drawn() {
        let all = [
            Drawn::Anchor { owner: 7, at: v3(1.5, -60.25, 3e6), way: v3(0.0, -1.0, 0.5) },
            Drawn::Tree { owner: 9, at: v3(-4.0, 70.0, 12.0) },
            Drawn::Cell { owner: 30, at: v3(8.0, 71.5, 12.0), beam: v3(-2.0, 0.5, 0.0) },
            Drawn::Ghost { owner: 4, at: v3(8.0, 71.5, -12.0), way: v3(0.5, 0.0, 0.25) },
        ];
        assert_eq!(decode(&encode(&all)).unwrap(), all);
        assert_eq!(decode(&[]).unwrap(), []);
        assert!(decode(&[1, 2, 3]).is_none());
        assert!(decode(&[9; RECORD]).is_none());
    }

    #[test]
    fn the_ring_trails_the_throw() {
        for way in [v3(1.0, 0.0, 0.0), v3(0.0, -1.0, 0.0), v3(0.3, 0.8, -0.5).normalize()] {
            let t = turn(way).map(f64::from);
            let put = |p: V3| v3(t[0] * p.x + t[1] * p.y + t[2] * p.z + t[3], t[4] * p.x + t[5] * p.y + t[6] * p.z + t[7], t[8] * p.x + t[9] * p.y + t[10] * p.z + t[11]);
            assert!(put(PIVOT).length() < 1e-5);
            let ring = put(v3(PIVOT.x, RING, PIVOT.z));
            assert!((ring + way * ((RING - PIVOT.y) * SCALE)).length() < 1e-5, "{ring:?}");
        }
    }

    #[test]
    fn a_cell_turns_about_its_middle() {
        let t = spun(0.7);
        for row in t.chunks_exact(4) {
            assert!((row[0] * 0.5 + row[1] * 0.5 + row[2] * 0.5 + row[3]).abs() < 1e-6);
        }
    }

    #[test]
    fn the_tree_is_a_small_cloud_on_a_trunk() {
        let (logs, leaves) = tree();
        assert!(leaves.len() < 400, "{}", leaves.len());
        assert!(leaves.len() > 100);
        assert!(leaves.iter().all(|l| !logs.contains(l) && l[1] >= 5));
    }
}
