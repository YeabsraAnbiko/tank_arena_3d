//! Headless game simulation. No rendering, no networking, no macroquad.
//!
//! The simulation lives on a flat 1440x800 plane (x, y). The renderer maps
//! it onto the XZ ground plane in 3D. Keeping the rules here makes them
//! unit-testable and lets the LAN host and the offline mode share them.

use std::f32::consts::PI;

pub const ARENA_W: f32 = 1800.0;
pub const ARENA_H: f32 = 1000.0;
/// Layouts are authored on the old 1440x800 plan, then spread out by this much.
const SPREAD: f32 = 1.25;
const BASE_W: f32 = ARENA_W / SPREAD;

fn spread(mut v: Vec<Obstacle>) -> Vec<Obstacle> {
    for o in &mut v {
        o.x = (o.x + o.w / 2.0) * SPREAD - o.w / 2.0;
        o.y = (o.y + o.h / 2.0) * SPREAD - o.h / 2.0;
    }
    v
}

fn spread_gates(mut v: Vec<Gate>) -> Vec<Gate> {
    for g in &mut v {
        g.x *= SPREAD;
        g.y *= SPREAD;
    }
    v
}

/// Whether nothing solid stands between two points (water and mud are flat).
pub fn sees(obstacles: &[Obstacle], a: (f32, f32), b: (f32, f32)) -> bool {
    let n = ((b.0 - a.0).hypot(b.1 - a.1) / 10.0).ceil().max(1.0) as u32;
    (1..n).all(|i| {
        let t = i as f32 / n as f32;
        let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        !obstacles.iter().any(|o| !matches!(o.kind, ObstacleKind::Pond | ObstacleKind::Mud) && x > o.x && x < o.x + o.w && y > o.y && y < o.y + o.h)
    })
}

pub const TANK_R: f32 = 18.0;
pub const TANK_SPEED: f32 = 110.0;
pub const TANK_ROT: f32 = 1.6;
pub const TANK_HP: i32 = 3;
pub const BULLET_SPEED: f32 = 480.0;
pub const BULLET_R: f32 = 4.0;
pub const MAX_BOUNCES: u32 = 2;
pub const MAX_AMMO: i32 = 5;
pub const FIRE_COOLDOWN: f32 = 0.18;
pub const RELOAD_TIME: f32 = 1.6;
pub const TAP_THRESHOLD: f32 = 0.16;
pub const PICKUP_R: f32 = 14.0;
pub const MAX_PICKUPS: usize = 3;
pub const SPEED_MULT: f32 = 1.6;
pub const RAPID_MULT: f32 = 0.35;
pub const BUFF_TIME: f32 = 6.0;
pub const SHIELD_TIME: f32 = 5.0;
// Drive (chase-camera) controls
pub const DRIVE_TURN: f32 = 3.4;
pub const REVERSE_MULT: f32 = 0.6;
pub const BOOST_MULT: f32 = 1.7;
/// Stamina is 0..1; these are per-second rates.
pub const BOOST_DRAIN: f32 = 1.0 / 1.3;
pub const BOOST_REGEN: f32 = 1.0 / 3.5;
pub const TURRET_RATE: f32 = 11.0;
/// Delay between the last kill and the game-over screen so the explosion plays.
pub const END_DELAY: f32 = 1.5;
/// Slow-down factor while a tank sits in mud.
pub const MUD_MULT: f32 = 0.55;

/// Selectable tank classes.
pub const KINDS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct TankStats {
    pub name: &'static str,
    pub blurb: &'static str,
    pub hp: i32,
    pub speed: f32,
    pub turn: f32,
    pub ammo: i32,
    pub cooldown: f32,
    pub reload: f32,
}

/// Seconds a tank takes to get up to speed (heavier = slower to start, slower to stop).
pub fn inertia(kind: u8) -> f32 {
    match kind {
        1 => 0.12,
        2 => 0.32,
        3 => 0.20,
        _ => 0.17,
    }
}

impl Tank {
    /// Eases the forward speed towards `want` (braking is quicker than accelerating).
    fn ease_speed(&mut self, want: f32, dt: f32) {
        let tau = inertia(self.kind) * 0.6 * if want.abs() < self.vfwd.abs() { 0.6 } else { 1.0 };
        self.vfwd += (want - self.vfwd) * (1.0 - (-dt / tau).exp());
        if want == 0.0 && self.vfwd.abs() < 1.0 {
            self.vfwd = 0.0;
        }
    }
}

pub fn stats(kind: u8) -> TankStats {
    match kind {
        1 => TankStats { name: "SCOUT", blurb: "Fast and nimble, thin armour", hp: 2, speed: 142.0, turn: 1.25, ammo: 5, cooldown: 0.15, reload: 1.3 },
        2 => TankStats { name: "HEAVY", blurb: "Slow but very tough", hp: 5, speed: 84.0, turn: 0.8, ammo: 4, cooldown: 0.30, reload: 2.1 },
        3 => TankStats { name: "GUNNER", blurb: "Big magazine, rapid fire", hp: 3, speed: 100.0, turn: 1.0, ammo: 8, cooldown: 0.09, reload: 2.4 },
        _ => TankStats { name: "STANDARD", blurb: "Balanced all-rounder", hp: TANK_HP, speed: TANK_SPEED, turn: 1.0, ammo: MAX_AMMO, cooldown: FIRE_COOLDOWN, reload: RELOAD_TIME },
    }
}

// ---------------------------------------------------------------- rng ----

#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u32(&mut self) -> u32 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }
    /// Uniform in [0, 1).
    pub fn f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f32()
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u32() as usize) % n.max(1)
    }
}

// ------------------------------------------------------------- pickups ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickupKind {
    Heal,
    Ammo,
    Speed,
    Rapid,
    Shield,
    /// Capture-the-flag only: a secret item the tank keeps until it uses it.
    Mystery,
}

impl PickupKind {
    pub const ALL: [PickupKind; 5] = [
        PickupKind::Heal,
        PickupKind::Ammo,
        PickupKind::Speed,
        PickupKind::Rapid,
        PickupKind::Shield,
    ];
    pub fn code(self) -> u8 {
        self as u8
    }
    pub fn from_code(c: u8) -> Option<Self> {
        if c == 5 {
            return Some(PickupKind::Mystery);
        }
        Self::ALL.get(c as usize).copied()
    }
    pub fn label(self) -> &'static str {
        match self {
            PickupKind::Heal => "REPAIR",
            PickupKind::Ammo => "RELOAD",
            PickupKind::Speed => "NITRO",
            PickupKind::Rapid => "RAPID",
            PickupKind::Shield => "SHIELD",
            PickupKind::Mystery => "MYSTERY",
        }
    }
    /// RGB colour used by the renderer and HUD.
    pub fn rgb(self) -> (f32, f32, f32) {
        match self {
            PickupKind::Heal => (0.35, 0.9, 0.4),
            PickupKind::Ammo => (0.9, 0.85, 0.3),
            PickupKind::Speed => (1.0, 0.65, 0.15),
            PickupKind::Rapid => (0.95, 0.35, 0.25),
            PickupKind::Shield => (0.35, 0.75, 1.0),
            PickupKind::Mystery => (0.75, 0.45, 1.0),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pickup {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub kind: PickupKind,
}

// ----------------------------------------------------------- obstacles ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ObstacleKind {
    Rock,
    Sandbag,
    /// Stack of wooden crates.
    Crate,
    /// Water: tanks cannot enter, bullets fly over it.
    Pond,
    /// Mud: slows tanks, bullets ignore it.
    Mud,
    Tree,
    /// Watch tower on stilts-like pillars (solid).
    Tower,
    /// Concrete barrier.
    Block,
}

#[derive(Clone, Debug)]
pub struct Obstacle {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub kind: ObstacleKind,
}

impl Obstacle {
    /// Tanks cannot drive through it.
    pub fn solid_tank(&self) -> bool {
        self.kind != ObstacleKind::Mud
    }
    /// Bullets bounce off it.
    pub fn solid_bullet(&self) -> bool {
        !matches!(self.kind, ObstacleKind::Mud | ObstacleKind::Pond)
    }
    /// Tall enough to block the chase camera.
    pub fn tall(&self) -> bool {
        self.solid_bullet()
    }
}

/// Fixed, left/right symmetric layout. Spawn lanes (x < 150 and x > 1290) stay
/// clear. Because it is fixed, it never has to be sent over the network.
pub fn default_obstacles() -> Vec<Obstacle> {
    spread(base_default_obstacles())
}

fn base_default_obstacles() -> Vec<Obstacle> {
    use ObstacleKind::*;
    let o = |x: f32, y: f32, w: f32, h: f32, kind| Obstacle { x, y, w, h, kind };
    // left half; every item is mirrored to the right side
    let left = [
        o(480.0, 150.0, 60.0, 60.0, Crate),
        o(480.0, 590.0, 60.0, 60.0, Crate),
        o(330.0, 140.0, 40.0, 120.0, Sandbag),
        o(330.0, 540.0, 40.0, 120.0, Sandbag),
        o(230.0, 340.0, 130.0, 120.0, Pond),
        o(540.0, 440.0, 150.0, 130.0, Mud),
        o(540.0, 230.0, 150.0, 110.0, Mud),
        o(590.0, 360.0, 60.0, 60.0, Rock),
        o(200.0, 90.0, 30.0, 30.0, Tree),
        o(200.0, 680.0, 30.0, 30.0, Tree),
        o(420.0, 330.0, 30.0, 30.0, Tree),
        o(420.0, 470.0, 30.0, 30.0, Tree),
        o(600.0, 160.0, 80.0, 30.0, Block),
        o(600.0, 610.0, 80.0, 30.0, Block),
    ];
    let mut v = Vec::new();
    for ob in left.iter() {
        v.push(ob.clone());
        v.push(Obstacle { x: BASE_W - ob.x - ob.w, ..ob.clone() });
    }
    // centre pieces (self-symmetric)
    v.push(o(680.0, 360.0, 80.0, 80.0, Tower));
    v.push(o(620.0, 60.0, 200.0, 30.0, Sandbag));
    v.push(o(620.0, 710.0, 200.0, 30.0, Sandbag));
    v
}

/// Machinery gates: fixed turrets that fire single shots at a steady
/// rhythm. A gate belongs to a team and its shots never hurt that team.
#[derive(Clone, Debug)]
pub struct Gate {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub team: u8,
    pub period: f32,
    /// Seconds until the next volley.
    pub timer: f32,
}

pub const GATE_OWNER: u32 = u32::MAX;
/// The last stretch before a volley, when the barrel glows.
pub const GATE_WARN: f32 = 0.8;
const GATE_SPEED: f32 = BULLET_SPEED * 0.85;

impl Gate {
    pub fn charging(&self) -> bool {
        self.timer < GATE_WARN
    }
}

/// The "Foundry" arena for capture the flag: a steel works with a slag pit in
/// the middle, walled-off centre lane and a pair of gates guarding each base.
pub fn foundry_obstacles() -> Vec<Obstacle> {
    spread(base_foundry_obstacles())
}

fn base_foundry_obstacles() -> Vec<Obstacle> {
    use ObstacleKind::*;
    let o = |x: f32, y: f32, w: f32, h: f32, kind| Obstacle { x, y, w, h, kind };
    let left = [
        // gate housings
        o(230.0, 240.0, 40.0, 40.0, Block),
        o(230.0, 520.0, 40.0, 40.0, Block),
        // cover and bottlenecks
        o(400.0, 110.0, 50.0, 50.0, Crate),
        o(400.0, 640.0, 50.0, 50.0, Crate),
        o(470.0, 330.0, 30.0, 140.0, Sandbag),
        o(330.0, 350.0, 110.0, 100.0, Pond),
        o(560.0, 200.0, 60.0, 60.0, Rock),
        o(560.0, 540.0, 60.0, 60.0, Rock),
        o(560.0, 40.0, 60.0, 90.0, Block),
        o(560.0, 670.0, 60.0, 90.0, Block),
        o(350.0, 180.0, 30.0, 30.0, Tree),
        o(350.0, 590.0, 30.0, 30.0, Tree),
    ];
    let mut v = Vec::new();
    for ob in left.iter() {
        v.push(ob.clone());
        v.push(Obstacle { x: BASE_W - ob.x - ob.w, ..ob.clone() });
    }
    // the slag pit and the tower over it
    v.push(o(620.0, 340.0, 200.0, 120.0, Mud));
    v.push(o(680.0, 360.0, 80.0, 80.0, Tower));
    v.push(o(705.0, 250.0, 30.0, 30.0, Tree));
    v.push(o(705.0, 520.0, 30.0, 30.0, Tree));
    v
}

/// Number of arenas: 0 classic meadow, 1 foundry, 2 facility.
pub const ARENAS: u8 = 3;

pub fn arena_name(a: u8) -> &'static str {
    match a {
        1 => "FOUNDRY",
        2 => "FACILITY",
        _ => "MEADOW",
    }
}

pub fn arena_obstacles(a: u8) -> Vec<Obstacle> {
    match a {
        1 => foundry_obstacles(),
        2 => facility_obstacles(),
        _ => default_obstacles(),
    }
}

pub fn arena_gates(a: u8) -> Vec<Gate> {
    match a {
        1 => foundry_gates(),
        2 => facility_gates(),
        _ => Vec::new(),
    }
}

/// The "Facility": a steel-floored bunker. Two bases at the ends, a grated
/// corridor down the middle behind staggered barriers, and a pair of turret
/// bays per team that shoot straight across the field, top ones down and
/// bottom ones up.
pub fn facility_obstacles() -> Vec<Obstacle> {
    spread(base_facility_obstacles())
}

fn base_facility_obstacles() -> Vec<Obstacle> {
    use ObstacleKind::*;
    let o = |x: f32, y: f32, w: f32, h: f32, kind| Obstacle { x, y, w, h, kind };
    let left = [
        // turret housings
        o(415.0, 130.0, 40.0, 40.0, Block),
        o(415.0, 630.0, 40.0, 40.0, Block),
        // corridor mouth walls with the entrance left open in the middle
        o(520.0, 40.0, 40.0, 250.0, Block),
        o(520.0, 510.0, 40.0, 250.0, Block),
        // shield in front of the flag
        o(150.0, 330.0, 30.0, 140.0, Block),
        // pillars narrowing the approach
        o(300.0, 300.0, 50.0, 50.0, Rock),
        o(300.0, 450.0, 50.0, 50.0, Rock),
        // crates in the corner bays
        o(300.0, 60.0, 50.0, 50.0, Crate),
        o(300.0, 690.0, 50.0, 50.0, Crate),
        // coolant spills that slow the corridor
        o(600.0, 350.0, 80.0, 100.0, Mud),
    ];
    let mut v = Vec::new();
    for ob in left.iter() {
        v.push(ob.clone());
        v.push(Obstacle { x: BASE_W - ob.x - ob.w, ..ob.clone() });
    }
    // staggered barriers in the middle of the corridor
    v.push(o(700.0, 200.0, 40.0, 110.0, Block));
    v.push(o(700.0, 490.0, 40.0, 110.0, Block));
    v
}

pub fn facility_gates() -> Vec<Gate> {
    spread_gates(base_facility_gates())
}

fn base_facility_gates() -> Vec<Gate> {
    let period = 2.6;
    let down = PI / 2.0;
    let mk = |x: f32, y: f32, angle: f32, team: u8, off: f32| Gate { x, y, angle, team, period, timer: off };
    vec![
        mk(435.0, 150.0, down, 0, 1.0),
        mk(435.0, 650.0, -down, 0, 1.0 + period / 2.0),
        mk(BASE_W - 435.0, 150.0, down, 1, 1.0 + period / 2.0),
        mk(BASE_W - 435.0, 650.0, -down, 1, 1.0),
    ]
}

/// Two gates per base, staggered, firing out into the arena.
pub fn foundry_gates() -> Vec<Gate> {
    spread_gates(base_foundry_gates())
}

fn base_foundry_gates() -> Vec<Gate> {
    let period = 2.6;
    let mk = |x: f32, y: f32, angle: f32, team: u8, off: f32| Gate { x, y, angle, team, period, timer: off };
    vec![
        mk(250.0, 260.0, 0.0, 0, 1.0),
        mk(250.0, 540.0, 0.0, 0, 1.0 + period / 2.0),
        mk(BASE_W - 250.0, 260.0, PI, 1, 1.0 + period / 2.0),
        mk(BASE_W - 250.0, 540.0, PI, 1, 1.0),
    ]
}

// --------------------------------------------------------------- tanks ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AiMode {
    Idle,
    Tap(f32),
    Drive(f32),
}

#[derive(Clone, Debug)]
pub struct Ai {
    pub mode: AiMode,
    /// Seconds until the AI may fire again.
    pub fire_wait: f32,
    /// Seconds until the AI considers driving.
    pub drive_wait: f32,
    /// Next point to head for while no enemy is in view.
    pub goal: Option<(f32, f32)>,
}

/// One player's input for a frame. `drive == false` is the classic scheme
/// (only `held` matters: tap = fire, hold = drive). `drive == true` is the
/// chase-camera scheme: steer/throttle drive the hull, `aim` is the absolute
/// turret angle (the camera yaw), `fire` is held for auto-fire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    pub drive: bool,
    pub held: bool,
    pub steer: f32,
    pub throttle: f32,
    pub fire: bool,
    pub boost: bool,
    pub reload: bool,
    pub aim: f32,
    /// Use the held mystery item (capture the flag).
    pub use_item: bool,
}

impl Default for Control {
    fn default() -> Self {
        Control { drive: false, held: false, steer: 0.0, throttle: 0.0, fire: false, boost: false, reload: false, aim: 0.0, use_item: false }
    }
}

impl Control {
    pub fn classic(held: bool) -> Control {
        Control { held, ..Default::default() }
    }

    pub fn encode(&self) -> String {
        format!(
            "{},{},{:.2},{:.2},{},{},{},{:.2},{}",
            self.drive as u8, self.held as u8, self.steer, self.throttle, self.fire as u8, self.boost as u8, self.reload as u8, self.aim, self.use_item as u8
        )
    }

    /// Accepts the full form and the legacy "0"/"1" classic form.
    pub fn decode(s: &str) -> Option<Control> {
        if s == "0" || s == "1" {
            return Some(Control::classic(s == "1"));
        }
        let f: Vec<&str> = s.split(',').collect();
        if f.len() != 8 && f.len() != 9 {
            return None;
        }
        let b = |x: &str| x == "1";
        let n = |x: &str| x.parse::<f32>().ok().filter(|v| v.is_finite());
        Some(Control {
            drive: b(f[0]),
            held: b(f[1]),
            steer: n(f[2])?.clamp(-1.0, 1.0),
            throttle: n(f[3])?.clamp(-1.0, 1.0),
            fire: b(f[4]),
            boost: b(f[5]),
            reload: b(f[6]),
            aim: n(f[7])?,
            use_item: f.get(8).map(|x| b(x)).unwrap_or(false),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Tank {
    pub id: u32,
    pub team: u8,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub hp: i32,
    pub alive: bool,
    pub ammo: i32,
    /// Seconds of reload left; 0 means not reloading.
    pub reload: f32,
    pub cooldown: f32,
    pub rot_dir: f32,
    pub held: bool,
    pub was_held: bool,
    pub hold_timer: f32,
    pub moving: bool,
    pub speed_t: f32,
    pub rapid_t: f32,
    pub shield_t: f32,
    /// Absolute turret angle. Equals `angle` in the classic scheme.
    pub turret: f32,
    /// Boost stamina, 0..1.
    pub stamina: f32,
    boost_lock: bool,
    /// Signed speed along the hull (units/s). Tanks have mass: it eases towards the
    /// wanted speed instead of jumping to it.
    pub vfwd: f32,
    pub kind: u8,
    pub mud: bool,
    /// Capture the flag: held mystery item (0 none, 1 bomb, 2 shield, 3 spread), spread-shot time left.
    pub item: u8,
    pub spread_t: f32,
    /// Seconds until respawn while destroyed (capture the flag).
    pub respawn_t: f32,
    pub(crate) dead_seen: bool,
    pub(crate) left: bool,
    pub(crate) last_hit: Option<u32>,
    pub(crate) item_prev: bool,
    /// Where this tank (re)spawns: x, y, angle.
    pub spawn: (f32, f32, f32),
    pub ctrl: Control,
    pub ai: Option<Ai>,
}

impl Tank {
    pub fn new(id: u32, team: u8, name: &str, x: f32, y: f32, angle: f32, ai: bool) -> Self {
        Tank {
            id,
            team,
            name: name.to_string(),
            x,
            y,
            angle,
            hp: TANK_HP,
            alive: true,
            ammo: MAX_AMMO,
            reload: 0.0,
            cooldown: 0.0,
            rot_dir: 1.0,
            held: false,
            was_held: false,
            hold_timer: 0.0,
            moving: false,
            speed_t: 0.0,
            rapid_t: 0.0,
            shield_t: 0.0,
            turret: angle,
            stamina: 1.0,
            boost_lock: false,
            vfwd: 0.0,
            kind: 0,
            mud: false,
            item: 0,
            spread_t: 0.0,
            respawn_t: 0.0,
            dead_seen: false,
            left: false,
            last_hit: None,
            item_prev: false,
            spawn: (x, y, angle),
            ctrl: Control::default(),
            ai: if ai {
                Some(Ai { mode: AiMode::Idle, fire_wait: 1.0, drive_wait: 1.5, goal: None })
            } else {
                None
            },
        }
    }

    /// Switch to a tank class (resets hp and ammo to that class's maximum).
    pub fn set_kind(&mut self, kind: u8) {
        self.kind = if (kind as usize) < KINDS { kind } else { 0 };
        self.hp = self.max_hp();
        self.ammo = self.max_ammo();
    }
    pub fn max_hp(&self) -> i32 {
        stats(self.kind).hp
    }
    pub fn max_ammo(&self) -> i32 {
        stats(self.kind).ammo
    }
    pub fn reload_time(&self) -> f32 {
        stats(self.kind).reload
    }
    pub fn reloading(&self) -> bool {
        self.reload > 0.0
    }
    pub fn speed(&self) -> f32 {
        stats(self.kind).speed * if self.speed_t > 0.0 { SPEED_MULT } else { 1.0 } * if self.mud { MUD_MULT } else { 1.0 }
    }
    pub fn cooldown_len(&self) -> f32 {
        stats(self.kind).cooldown * if self.rapid_t > 0.0 { RAPID_MULT } else { 1.0 }
    }
    pub fn can_fire(&self) -> bool {
        self.alive && self.ammo > 0 && !self.reloading() && self.cooldown <= 0.0
    }
}

// --------------------------------------------------------------- misc ----

#[derive(Clone, Debug)]
pub struct Bullet {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub bounces: u32,
    pub owner: u32,
    pub team: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Fire,
    Bounce,
    Hit,
    Explode,
    Pickup,
}

impl EventKind {
    pub fn code(self) -> char {
        match self {
            EventKind::Fire => 'F',
            EventKind::Bounce => 'B',
            EventKind::Hit => 'H',
            EventKind::Explode => 'X',
            EventKind::Pickup => 'P',
        }
    }
    pub fn from_code(c: &str) -> Option<Self> {
        Some(match c {
            "F" => EventKind::Fire,
            "B" => EventKind::Bounce,
            "H" => EventKind::Hit,
            "X" => EventKind::Explode,
            "P" => EventKind::Pickup,
            _ => return None,
        })
    }
}

/// A one-shot happening used for particles and sound. `a` is the angle for
/// muzzle flashes and the pickup kind code for pickup events.
#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub kind: EventKind,
    pub x: f32,
    pub y: f32,
    pub a: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Playing,
    GameOver,
}

#[derive(Clone, Debug)]
pub struct PlayerSpec {
    pub id: u32,
    pub name: String,
    pub team: u8,
    pub ai: bool,
    pub kind: u8,
}

// -------------------------------------------------------------- world ----

pub struct World {
    pub tanks: Vec<Tank>,
    pub bullets: Vec<Bullet>,
    pub obstacles: Vec<Obstacle>,
    pub pickups: Vec<Pickup>,
    pub events: Vec<Event>,
    pub phase: Phase,
    /// Winning team, or None for a draw. Only meaningful in GameOver.
    pub winner: Option<u8>,
    pub spawn_timer: f32,
    pub end_timer: Option<f32>,
    pub time: f32,
    pub(crate) rng: Rng,
    pub(crate) next_pickup_id: u32,
    /// Present only in capture-the-flag matches.
    pub ctf: Option<crate::ctf::Ctf>,
    /// Machinery gates (Foundry and Facility arenas).
    pub gates: Vec<Gate>,
    /// Which arena this match is played in (see `ARENAS`).
    pub arena: u8,
}

pub(crate) fn wrap_angle(mut a: f32) -> f32 {
    while a > PI {
        a -= 2.0 * PI;
    }
    while a < -PI {
        a += 2.0 * PI;
    }
    a
}

/// If a circle overlaps the rect, return the pushed-out centre and the
/// contact normal.
pub(crate) fn circle_rect(x: f32, y: f32, r: f32, o: &Obstacle) -> Option<(f32, f32, f32, f32)> {
    let cx = x.clamp(o.x, o.x + o.w);
    let cy = y.clamp(o.y, o.y + o.h);
    let dx = x - cx;
    let dy = y - cy;
    let d2 = dx * dx + dy * dy;
    if d2 >= r * r {
        return None;
    }
    if d2 > 1e-6 {
        let d = d2.sqrt();
        let (nx, ny) = (dx / d, dy / d);
        return Some((cx + nx * r, cy + ny * r, nx, ny));
    }
    // Centre is inside the rect: leave through the nearest face.
    let left = x - o.x;
    let right = o.x + o.w - x;
    let top = y - o.y;
    let bottom = o.y + o.h - y;
    let m = left.min(right).min(top).min(bottom);
    if m == left {
        Some((o.x - r, y, -1.0, 0.0))
    } else if m == right {
        Some((o.x + o.w + r, y, 1.0, 0.0))
    } else if m == top {
        Some((x, o.y - r, 0.0, -1.0))
    } else {
        Some((x, o.y + o.h + r, 0.0, 1.0))
    }
}

impl World {
    pub fn new_match(specs: &[PlayerSpec], seed: u64) -> World {
        let mut tanks = Vec::new();
        for team in 0..2u8 {
            let members: Vec<&PlayerSpec> = specs.iter().filter(|s| s.team == team).collect();
            let n = members.len();
            for (k, s) in members.iter().enumerate() {
                let y = ARENA_H * (k as f32 + 1.0) / (n as f32 + 1.0);
                let (x, angle) = if team == 0 { (90.0, 0.0) } else { (ARENA_W - 90.0, PI) };
                let mut t = Tank::new(s.id, s.team, &s.name, x, y, angle, s.ai);
                t.spawn = (x, y, angle);
                t.set_kind(s.kind);
                tanks.push(t);
            }
        }
        World {
            tanks,
            bullets: Vec::new(),
            obstacles: default_obstacles(),
            pickups: Vec::new(),
            events: Vec::new(),
            phase: Phase::Playing,
            winner: None,
            spawn_timer: 5.0,
            end_timer: None,
            time: 0.0,
            rng: Rng::new(seed),
            next_pickup_id: 1,
            ctf: None,
            gates: Vec::new(),
            arena: 0,
        }
    }

    pub fn tank(&self, id: u32) -> Option<&Tank> {
        self.tanks.iter().find(|t| t.id == id)
    }
    pub fn tank_mut(&mut self, id: u32) -> Option<&mut Tank> {
        self.tanks.iter_mut().find(|t| t.id == id)
    }

    /// Remove a player mid-game (disconnect). Counts as being destroyed.
    pub fn kill_player(&mut self, id: u32) {
        if let Some(t) = self.tank_mut(id) {
            t.left = true;
            if t.alive {
                t.alive = false;
                t.hp = 0;
                let (x, y) = (t.x, t.y);
                self.events.push(Event { kind: EventKind::Explode, x, y, a: 0.0 });
            }
        }
    }

    fn alive_teams(&self) -> Vec<u8> {
        let mut teams: Vec<u8> = Vec::new();
        for t in self.tanks.iter().filter(|t| t.alive) {
            if !teams.contains(&t.team) {
                teams.push(t.team);
            }
        }
        teams
    }

    /// Advances the world in small fixed slices so a slow frame (phones) cannot make
    /// bullets skip across thin walls or bounce differently from the aim preview.
    pub fn step(&mut self, dt: f32) {
        let mut left = dt.min(0.05);
        while left > 1e-6 {
            let d = left.min(1.0 / 120.0);
            self.step_once(d);
            left -= d;
        }
    }

    fn step_once(&mut self, dt: f32) {
        self.time += dt;
        if self.phase == Phase::GameOver {
            // Bullets and particles may keep flying; tanks stop.
            self.update_bullets(dt);
            return;
        }
        self.update_gates(dt);

        if self.ctf.is_some() {
            self.ctf_ai(dt);
        } else {
            self.run_ai(dt);
        }

        let mut new_bullets = Vec::new();
        for t in self.tanks.iter_mut() {
            Self::update_tank(t, dt, &mut new_bullets, &mut self.events);
        }
        self.bullets.extend(new_bullets);

        self.collide_tanks();
        self.update_bullets(dt);
        self.update_pickups(dt);

        if self.ctf.is_some() {
            self.ctf_update(dt);
            return;
        }
        if self.tanks.len() >= 2 {
            if self.alive_teams().len() <= 1 {
                let t = self.end_timer.get_or_insert(END_DELAY);
                *t -= dt;
                if *t <= 0.0 {
                    self.phase = Phase::GameOver;
                    self.winner = self.alive_teams().first().copied();
                }
            } else {
                self.end_timer = None;
            }
        }
    }

    // ---- tank logic (shared by humans, remote players, and AI) ----------

    fn update_tank(t: &mut Tank, dt: f32, out: &mut Vec<Bullet>, events: &mut Vec<Event>) {
        if !t.alive {
            return;
        }
        // combat timers
        t.cooldown = (t.cooldown - dt).max(0.0);
        if t.reload > 0.0 {
            t.reload -= dt;
            if t.reload <= 0.0 {
                t.reload = 0.0;
                t.ammo = t.max_ammo();
            }
        }
        t.speed_t = (t.speed_t - dt).max(0.0);
        t.rapid_t = (t.rapid_t - dt).max(0.0);
        t.shield_t = (t.shield_t - dt).max(0.0);
        t.spread_t = (t.spread_t - dt).max(0.0);

        if t.ctrl.drive {
            Self::update_drive(t, dt, out, events);
            return;
        }
        t.turret = t.angle;

        // Tap = fire and reverse spin. Hold = stop spinning and drive.
        if t.held {
            if !t.was_held {
                t.hold_timer = 0.0;
            }
            t.hold_timer += dt;
            if !t.moving && t.hold_timer >= TAP_THRESHOLD {
                t.moving = true;
            }
        } else if t.was_held {
            if !t.moving {
                Self::fire(t, out, events);
                t.rot_dir = -t.rot_dir;
            } else {
                t.moving = false;
            }
            t.hold_timer = 0.0;
        }
        t.was_held = t.held;

        let want = if t.moving { t.speed() } else { 0.0 };
        t.ease_speed(want, dt);
        let s = t.vfwd * dt;
        t.x += t.angle.cos() * s;
        t.y += t.angle.sin() * s;
        if !t.moving {
            t.angle = wrap_angle(t.angle + t.rot_dir * TANK_ROT * stats(t.kind).turn * dt);
        }
        t.turret = t.angle;
    }

    /// Chase-camera scheme: steer/throttle drive the hull, the turret slews
    /// toward `ctrl.aim`, `fire` auto-fires within the magazine, Shift boost
    /// burns stamina, and `reload` tops up the magazine on demand.
    fn update_drive(t: &mut Tank, dt: f32, out: &mut Vec<Bullet>, events: &mut Vec<Event>) {
        let c = t.ctrl;
        // leave the classic state machine clean in case the scheme switches
        t.moving = false;
        t.was_held = false;
        t.hold_timer = 0.0;

        t.angle = wrap_angle(t.angle + c.steer.clamp(-1.0, 1.0) * DRIVE_TURN * stats(t.kind).turn * dt);
        let th = c.throttle.clamp(-1.0, 1.0);
        let mut speed = t.speed() * th.abs() * if th < 0.0 { REVERSE_MULT } else { 1.0 };

        if t.boost_lock && t.stamina >= 0.3 {
            t.boost_lock = false;
        }
        if c.boost && th != 0.0 && t.stamina > 0.0 && !t.boost_lock {
            speed *= BOOST_MULT;
            t.stamina = (t.stamina - BOOST_DRAIN * dt).max(0.0);
            if t.stamina <= 0.0 {
                t.boost_lock = true; // must recover a bit before boosting again
            }
        } else {
            t.stamina = (t.stamina + BOOST_REGEN * dt).min(1.0);
        }
        let dir = if th < 0.0 { -1.0 } else { 1.0 };
        t.ease_speed(speed * dir, dt);
        let v = t.vfwd;
        t.x += t.angle.cos() * v * dt;
        t.y += t.angle.sin() * v * dt;

        let d = wrap_angle(c.aim - t.turret);
        let step = TURRET_RATE * dt;
        t.turret = wrap_angle(t.turret + d.clamp(-step, step));

        if c.reload && t.ammo < t.max_ammo() && !t.reloading() {
            t.reload = t.reload_time();
        }
        if c.fire {
            Self::fire(t, out, events);
        }
    }

    fn fire(t: &mut Tank, out: &mut Vec<Bullet>, events: &mut Vec<Event>) -> bool {
        if !t.can_fire() {
            return false;
        }
        let muzzle = TANK_R + 8.0;
        let fan: &[f32] = if t.spread_t > 0.0 { &[-0.22, 0.0, 0.22] } else { &[0.0] };
        let (mut bx, mut by) = (t.x, t.y);
        for off in fan {
            let a = t.turret + off;
            let (c, s) = (a.cos(), a.sin());
            (bx, by) = (t.x + c * muzzle, t.y + s * muzzle);
            out.push(Bullet { x: bx, y: by, vx: c * BULLET_SPEED, vy: s * BULLET_SPEED, bounces: 0, owner: t.id, team: t.team });
        }
        events.push(Event { kind: EventKind::Fire, x: bx, y: by, a: t.turret });
        t.ammo -= 1;
        t.cooldown = t.cooldown_len();
        if t.ammo <= 0 {
            t.reload = t.reload_time();
        }
        true
    }

    fn collide_tanks(&mut self) {
        for t in self.tanks.iter_mut().filter(|t| t.alive) {
            for o in self.obstacles.iter().filter(|o| o.solid_tank()) {
                if let Some((nx, ny, _, _)) = circle_rect(t.x, t.y, TANK_R, o) {
                    t.x = nx;
                    t.y = ny;
                }
            }
            t.mud = self
                .obstacles
                .iter()
                .any(|o| o.kind == ObstacleKind::Mud && t.x > o.x && t.x < o.x + o.w && t.y > o.y && t.y < o.y + o.h);
            t.x = t.x.clamp(TANK_R, ARENA_W - TANK_R);
            t.y = t.y.clamp(TANK_R, ARENA_H - TANK_R);
        }
        let n = self.tanks.len();
        for i in 0..n {
            for j in (i + 1)..n {
                if !self.tanks[i].alive || !self.tanks[j].alive {
                    continue;
                }
                let dx = self.tanks[j].x - self.tanks[i].x;
                let dy = self.tanks[j].y - self.tanks[i].y;
                let d = (dx * dx + dy * dy).sqrt();
                let min = TANK_R * 2.0;
                if d < min && d > 1e-4 {
                    let push = (min - d) / 2.0;
                    let (ux, uy) = (dx / d, dy / d);
                    self.tanks[i].x -= ux * push;
                    self.tanks[i].y -= uy * push;
                    self.tanks[j].x += ux * push;
                    self.tanks[j].y += uy * push;
                }
            }
        }
    }

    /// Count down each gate and let it loose when its time comes.
    /// Move the match into another arena.
    pub fn set_arena(&mut self, arena: u8) {
        let a = arena % ARENAS;
        self.arena = a;
        self.obstacles = arena_obstacles(a);
        self.gates = arena_gates(a);
    }

    fn update_gates(&mut self, dt: f32) {
        let mut shots = Vec::new();
        let mut evs = Vec::new();
        for g in self.gates.iter_mut() {
            g.timer -= dt;
            if g.timer <= 0.0 {
                g.timer += g.period;
                let (c, s) = (g.angle.cos(), g.angle.sin());
                shots.push(Bullet { x: g.x + c * 34.0, y: g.y + s * 34.0, vx: c * GATE_SPEED, vy: s * GATE_SPEED, bounces: 0, owner: GATE_OWNER, team: g.team });
                evs.push(Event { kind: EventKind::Fire, x: g.x, y: g.y, a: g.angle });
            }
        }
        self.bullets.extend(shots);
        self.events.extend(evs);
    }

    fn update_bullets(&mut self, dt: f32) {
        let mut bullets = std::mem::take(&mut self.bullets);
        bullets.retain_mut(|b| self.step_bullet(b, dt));
        self.bullets = bullets;
    }

    /// Returns false when the bullet is spent.
    fn step_bullet(&mut self, b: &mut Bullet, dt: f32) -> bool {
        b.x += b.vx * dt;
        b.y += b.vy * dt;

        // Tanks. Teammates are never hurt (friendly-fire shield).
        for t in self.tanks.iter_mut() {
            if !t.alive || t.team == b.team {
                continue;
            }
            let dx = t.x - b.x;
            let dy = t.y - b.y;
            let r = TANK_R + BULLET_R;
            if dx * dx + dy * dy < r * r {
                self.events.push(Event { kind: EventKind::Hit, x: b.x, y: b.y, a: 0.0 });
                if t.shield_t <= 0.0 {
                    t.hp -= 1;
                    t.last_hit = Some(b.owner);
                    if t.hp <= 0 {
                        t.alive = false;
                        t.hp = 0;
                        self.events.push(Event { kind: EventKind::Explode, x: t.x, y: t.y, a: 0.0 });
                    }
                }
                return false;
            }
        }

        // Walls and obstacles: reflect, then die after MAX_BOUNCES.
        let bounced = Self::bounce(&self.obstacles, b);
        if bounced {
            self.events.push(Event { kind: EventKind::Bounce, x: b.x, y: b.y, a: 0.0 });
            b.bounces += 1;
            if b.bounces > MAX_BOUNCES {
                return false;
            }
        }
        true
    }

    /// Reflect a bullet off the arena walls and obstacles. True if it bounced.
    fn bounce(obstacles: &[Obstacle], b: &mut Bullet) -> bool {
        let mut bounced = false;
        if b.x < BULLET_R {
            b.x = BULLET_R;
            b.vx = b.vx.abs();
            bounced = true;
        } else if b.x > ARENA_W - BULLET_R {
            b.x = ARENA_W - BULLET_R;
            b.vx = -b.vx.abs();
            bounced = true;
        }
        if b.y < BULLET_R {
            b.y = BULLET_R;
            b.vy = b.vy.abs();
            bounced = true;
        } else if b.y > ARENA_H - BULLET_R {
            b.y = ARENA_H - BULLET_R;
            b.vy = -b.vy.abs();
            bounced = true;
        }
        for o in obstacles.iter().filter(|o| o.solid_bullet()) {
            if let Some((nx, ny, ux, uy)) = circle_rect(b.x, b.y, BULLET_R, o) {
                b.x = nx;
                b.y = ny;
                let dot = b.vx * ux + b.vy * uy;
                if dot < 0.0 {
                    b.vx -= 2.0 * dot * ux;
                    b.vy -= 2.0 * dot * uy;
                }
                bounced = true;
            }
        }
        bounced
    }

    /// Predict a shot fired from a tank at (x, y) along `angle`: the points
    /// where its path starts, bounces and ends, plus whether it ends on an
    /// enemy of `team`. Used for the aim line.
    pub fn trace_shot(&self, x: f32, y: f32, angle: f32, team: u8) -> (Vec<(f32, f32)>, bool) {
        let (c, s) = (angle.cos(), angle.sin());
        let muzzle = TANK_R + 8.0;
        let mut b = Bullet { x: x + c * muzzle, y: y + s * muzzle, vx: c * BULLET_SPEED, vy: s * BULLET_SPEED, bounces: 0, owner: 0, team };
        let mut pts = vec![(b.x, b.y)];
        let dt = 2.0 / BULLET_SPEED; // 2 units per step
        for _ in 0..1500 {
            b.x += b.vx * dt;
            b.y += b.vy * dt;
            let r = TANK_R + BULLET_R;
            if self.tanks.iter().any(|t| t.alive && t.team != team && (t.x - b.x).hypot(t.y - b.y) < r) {
                pts.push((b.x, b.y));
                return (pts, true);
            }
            if Self::bounce(&self.obstacles, &mut b) {
                pts.push((b.x, b.y));
                b.bounces += 1;
                if b.bounces > MAX_BOUNCES {
                    return (pts, false);
                }
            }
        }
        pts.push((b.x, b.y));
        (pts, false)
    }

    // ---- pickups --------------------------------------------------------

    fn update_pickups(&mut self, dt: f32) {
        self.spawn_timer -= dt;
        if self.spawn_timer <= 0.0 {
            self.spawn_timer = self.rng.range(7.0, 13.0);
            if self.ctf.is_some() {
                self.spawn_timer = self.rng.range(5.0, 9.0);
            }
            let cap = if self.ctf.is_some() { MAX_PICKUPS + 3 } else { MAX_PICKUPS };
            if self.pickups.len() < cap {
                self.spawn_pickup();
            }
        }
        let mut taken: Vec<(usize, usize)> = Vec::new();
        for (pi, p) in self.pickups.iter().enumerate() {
            for (ti, t) in self.tanks.iter().enumerate() {
                if !t.alive || (p.kind == PickupKind::Mystery && t.item != 0) {
                    continue;
                }
                let (dx, dy) = (t.x - p.x, t.y - p.y);
                let r = TANK_R + PICKUP_R;
                if dx * dx + dy * dy < r * r {
                    taken.push((pi, ti));
                    break;
                }
            }
        }
        for &(pi, ti) in taken.iter().rev() {
            // Index-safe: `taken` has one entry per pickup, ascending.
            let p = self.pickups.remove(pi);
            if p.kind == PickupKind::Mystery {
                self.tanks[ti].item = 1 + self.rng.below(3) as u8;
            }
            Self::apply_pickup(&mut self.tanks[ti], p.kind);
            self.events.push(Event { kind: EventKind::Pickup, x: p.x, y: p.y, a: p.kind.code() as f32 });
        }
    }

    pub fn apply_pickup(t: &mut Tank, kind: PickupKind) {
        match kind {
            PickupKind::Heal => t.hp = (t.hp + 1).min(t.max_hp()),
            PickupKind::Ammo => {
                t.ammo = t.max_ammo();
                t.reload = 0.0;
            }
            PickupKind::Speed => t.speed_t = BUFF_TIME,
            PickupKind::Rapid => t.rapid_t = BUFF_TIME,
            PickupKind::Shield => t.shield_t = SHIELD_TIME,
            PickupKind::Mystery => {}
        }
    }

    fn spawn_pickup(&mut self) {
        for _ in 0..30 {
            let x = self.rng.range(70.0, ARENA_W - 70.0);
            let y = self.rng.range(70.0, ARENA_H - 70.0);
            let blocked = self.obstacles.iter().any(|o| o.kind != ObstacleKind::Mud && circle_rect(x, y, PICKUP_R + 14.0, o).is_some());
            let near_tank = self.tanks.iter().any(|t| t.alive && (t.x - x).hypot(t.y - y) < 60.0);
            let near_pickup = self.pickups.iter().any(|p| (p.x - x).hypot(p.y - y) < 60.0);
            if !blocked && !near_tank && !near_pickup {
                let kind = if self.ctf.is_some() && self.rng.f32() < 0.65 {
                    PickupKind::Mystery
                } else {
                    PickupKind::ALL[self.rng.below(PickupKind::ALL.len())]
                };
                let id = self.next_pickup_id;
                self.next_pickup_id += 1;
                self.pickups.push(Pickup { id, x, y, kind });
                return;
            }
        }
    }

    // ---- AI -------------------------------------------------------------

    fn run_ai(&mut self, dt: f32) {
        let snapshot: Vec<(u32, u8, f32, f32, bool)> =
            self.tanks.iter().map(|t| (t.id, t.team, t.x, t.y, t.alive)).collect();
        for i in 0..self.tanks.len() {
            let t = &mut self.tanks[i];
            let can_fire = t.can_fire();
            let Some(ai) = t.ai.as_mut() else { continue };
            if !t.alive {
                t.held = false;
                continue;
            }
            ai.fire_wait -= dt;
            ai.drive_wait -= dt;
            match ai.mode {
                AiMode::Tap(left) => {
                    t.held = true;
                    let left = left - dt;
                    ai.mode = if left <= 0.0 { AiMode::Idle } else { AiMode::Tap(left) };
                    if left <= 0.0 {
                        t.held = false;
                    }
                }
                AiMode::Drive(left) => {
                    t.held = true;
                    let left = left - dt;
                    if left <= 0.0 {
                        t.held = false;
                        ai.mode = AiMode::Idle;
                        ai.drive_wait = self.rng.range(1.2, 3.0);
                    } else {
                        ai.mode = AiMode::Drive(left);
                    }
                }
                AiMode::Idle => {
                    t.held = false;
                    // nearest enemy
                    let target = snapshot
                        .iter()
                        .filter(|s| s.4 && s.1 != t.team && (s.2 - t.x).hypot(s.3 - t.y) < 750.0 && sees(&self.obstacles, (t.x, t.y), (s.2, s.3)))
                        .min_by(|a, b| {
                            let da = (a.2 - t.x).hypot(a.3 - t.y);
                            let db = (b.2 - t.x).hypot(b.3 - t.y);
                            da.partial_cmp(&db).unwrap()
                        });
                    if let Some(&(_, _, tx, ty, _)) = target {
                        let diff = wrap_angle((ty - t.y).atan2(tx - t.x) - t.angle);
                        if diff.abs() < 0.07 && ai.fire_wait <= 0.0 && can_fire {
                            ai.mode = AiMode::Tap(0.07);
                            ai.fire_wait = self.rng.range(0.7, 1.6);
                            continue;
                        }
                    }
                    // nobody in view: sweep towards the enemy, with a spell at a patrol post every third leg
                    let mut ready = true;
                    if target.is_some() {
                        ai.goal = None;
                    } else if ai.drive_wait <= 0.0 {
                        let goal = *ai.goal.get_or_insert_with(|| {
                            let posts = [(0.3, 0.2), (0.7, 0.3), (0.7, 0.8), (0.3, 0.7)];
                            let leg = (self.time / 12.0) as usize + t.id as usize;
                            let enemy = snapshot.iter().filter(|s| s.4 && s.1 != t.team).map(|s| (s.2, s.3)).next();
                            let (px, py) = posts[leg % posts.len()];
                            let dest = match enemy {
                                Some(e) if leg % 3 != 0 => e,
                                _ => (px * ARENA_W, py * ARENA_H),
                            };
                            let path = crate::ctf::cached_path(&self.obstacles, (t.x, t.y), dest);
                            path.get(3).or_else(|| path.last()).copied().unwrap_or(dest)
                        });
                        let diff = wrap_angle((goal.1 - t.y).atan2(goal.0 - t.x) - t.angle);
                        ready = diff.abs() < 0.25 || ai.drive_wait < -6.0;
                    }
                    if ai.drive_wait <= 0.0 && ready {
                        ai.goal = None;
                        ai.mode = AiMode::Drive(self.rng.range(0.45, 1.1));
                    }
                }
            }
        }
    }

    // ---- network snapshots ---------------------------------------------

    pub fn encode_state(&self, events: &[Event]) -> String {
        let phase = if self.phase == Phase::Playing { 'P' } else { 'G' };
        let winner = self.winner.map(|w| w as i32).unwrap_or(-1);
        let tanks: Vec<String> = self
            .tanks
            .iter()
            .map(|t| {
                format!(
                    "{},{:.1},{:.1},{:.2},{},{},{},{:.1},{:.1},{:.1},{:.1},{:.2},{:.2}",
                    t.id,
                    t.x,
                    t.y,
                    t.angle,
                    t.hp,
                    t.alive as u8,
                    t.ammo,
                    t.reload,
                    t.speed_t,
                    t.rapid_t,
                    t.shield_t,
                    t.turret,
                    t.stamina
                )
            })
            .collect();
        let bullets: Vec<String> = self
            .bullets
            .iter()
            .map(|b| format!("{:.1},{:.1},{:.2}", b.x, b.y, b.vy.atan2(b.vx)))
            .collect();
        let pickups: Vec<String> =
            self.pickups.iter().map(|p| format!("{},{:.0},{:.0},{}", p.id, p.x, p.y, p.kind.code())).collect();
        let evs: Vec<String> =
            events.iter().map(|e| format!("{},{:.0},{:.0},{:.2}", e.kind.code(), e.x, e.y, e.a)).collect();
        let mut out = format!("STATE:{}:{}:{}:{}:{}:{}", phase, winner, tanks.join(";"), bullets.join(";"), pickups.join(";"), evs.join(";"));
        if let Some(c) = &self.ctf {
            out.push(':');
            out.push_str(&c.encode(self));
        } else if !self.gates.is_empty() {
            // gate timers keep the barrels glowing in step on every screen
            let g: Vec<String> = self.gates.iter().map(|g| format!("{:.2}", g.timer)).collect();
            out.push_str(&format!(":0|||||{}", g.join(";")));
        }
        out
    }

    /// Apply a snapshot produced by `encode_state`. Returns the events it
    /// carried, or None if the packet is malformed.
    pub fn apply_state(&mut self, msg: &str) -> Option<Vec<Event>> {
        let parts: Vec<&str> = msg.splitn(8, ':').collect();
        if (parts.len() != 7 && parts.len() != 8) || parts[0] != "STATE" {
            return None;
        }
        let pf = |s: &str| s.parse::<f32>().ok();
        self.phase = if parts[1] == "G" { Phase::GameOver } else { Phase::Playing };
        let w: i32 = parts[2].parse().ok()?;
        self.winner = if w >= 0 { Some(w as u8) } else { None };

        for rec in parts[3].split(';').filter(|s| !s.is_empty()) {
            let f: Vec<&str> = rec.split(',').collect();
            if f.len() != 13 {
                return None;
            }
            let id: u32 = f[0].parse().ok()?;
            if let Some(t) = self.tank_mut(id) {
                t.x = pf(f[1])?;
                t.y = pf(f[2])?;
                t.angle = pf(f[3])?;
                t.hp = f[4].parse().ok()?;
                t.alive = f[5] == "1";
                t.ammo = f[6].parse().ok()?;
                t.reload = pf(f[7])?;
                t.speed_t = pf(f[8])?;
                t.rapid_t = pf(f[9])?;
                t.shield_t = pf(f[10])?;
                t.turret = pf(f[11])?;
                t.stamina = pf(f[12])?;
            }
        }
        self.bullets.clear();
        for rec in parts[4].split(';').filter(|s| !s.is_empty()) {
            let f: Vec<&str> = rec.split(',').collect();
            if f.len() != 3 {
                return None;
            }
            let ang = pf(f[2])?;
            self.bullets.push(Bullet {
                x: pf(f[0])?,
                y: pf(f[1])?,
                vx: ang.cos() * BULLET_SPEED,
                vy: ang.sin() * BULLET_SPEED,
                bounces: 0,
                owner: 0,
                team: 0,
            });
        }
        self.pickups.clear();
        for rec in parts[5].split(';').filter(|s| !s.is_empty()) {
            let f: Vec<&str> = rec.split(',').collect();
            if f.len() != 4 {
                return None;
            }
            self.pickups.push(Pickup {
                id: f[0].parse().ok()?,
                x: pf(f[1])?,
                y: pf(f[2])?,
                kind: PickupKind::from_code(f[3].parse().ok()?)?,
            });
        }
        let mut events = Vec::new();
        for rec in parts[6].split(';').filter(|s| !s.is_empty()) {
            let f: Vec<&str> = rec.split(',').collect();
            if f.len() != 4 {
                continue;
            }
            if let (Some(kind), Some(x), Some(y), Some(a)) = (EventKind::from_code(f[0]), pf(f[1]), pf(f[2]), pf(f[3])) {
                events.push(Event { kind, x, y, a });
            }
        }
        if let Some(sec) = parts.get(7) {
            crate::ctf::apply(self, sec);
        }
        Some(events)
    }
}

// -------------------------------------------------------------- tests ----

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(id: u32, team: u8, ai: bool) -> PlayerSpec {
        PlayerSpec { id, name: format!("P{id}"), team, ai, kind: 0 }
    }

    fn duel() -> World {
        World::new_match(&[spec(0, 0, false), spec(1, 1, false)], 7)
    }

    /// Simulate a quick tap: held for 0.08s then released.
    fn tap(w: &mut World, id: u32) {
        w.tank_mut(id).unwrap().held = true;
        for _ in 0..5 {
            w.step(0.016);
        }
        w.tank_mut(id).unwrap().held = false;
        w.step(0.016);
    }

    #[test]
    fn tap_fires_and_reverses_spin() {
        let mut w = duel();
        let before = w.tank(0).unwrap().rot_dir;
        tap(&mut w, 0);
        assert_eq!(w.bullets.len(), 1);
        assert_eq!(w.tank(0).unwrap().ammo, MAX_AMMO - 1);
        assert_eq!(w.tank(0).unwrap().rot_dir, -before);
    }

    #[test]
    fn hold_drives_and_release_does_not_fire() {
        let mut w = duel();
        let x0 = w.tank(0).unwrap().x;
        w.tank_mut(0).unwrap().held = true;
        for _ in 0..60 {
            w.step(0.016);
        }
        w.tank_mut(0).unwrap().held = false;
        w.step(0.016);
        assert!(w.tank(0).unwrap().x != x0, "tank should have moved");
        assert!(w.bullets.is_empty(), "driving must not fire");
        assert!(!w.tank(0).unwrap().moving);
    }

    #[test]
    fn magazine_empties_then_reloads() {
        let mut w = duel();
        w.tank_mut(0).unwrap().cooldown = 0.0;
        for _ in 0..MAX_AMMO {
            tap(&mut w, 0);
            for _ in 0..20 {
                w.step(0.016); // let the cooldown pass
            }
            // keep the bullets from killing anyone: remove them
            w.bullets.clear();
        }
        let t = w.tank(0).unwrap();
        assert_eq!(t.ammo, 0);
        assert!(t.reloading());
        tap(&mut w, 0);
        assert!(w.bullets.is_empty(), "cannot fire while reloading");
        for _ in 0..120 {
            w.step(0.016);
        }
        let t = w.tank(0).unwrap();
        assert_eq!(t.ammo, MAX_AMMO);
        assert!(!t.reloading());
    }

    #[test]
    fn bullet_bounces_twice_then_dies() {
        let mut w = duel();
        // Free lane at the top, fired straight at the right wall.
        w.tanks.clear();
        w.bullets.push(Bullet { x: 500.0, y: 30.0, vx: BULLET_SPEED, vy: 0.0, bounces: 0, owner: 9, team: 0 });
        let mut bounces = 0;
        for _ in 0..900 {
            w.step(0.016);
            bounces += w.events.iter().filter(|e| e.kind == EventKind::Bounce).count();
            w.events.clear();
            if w.bullets.is_empty() {
                break;
            }
        }
        assert!(w.bullets.is_empty());
        assert_eq!(bounces as u32, MAX_BOUNCES + 1);
    }

    #[test]
    fn bullet_hits_enemy_but_not_teammate() {
        let specs = [spec(0, 0, false), spec(1, 0, false), spec(2, 1, false)];
        let mut w = World::new_match(&specs, 3);
        w.tank_mut(0).unwrap().x = 100.0;
        w.tank_mut(0).unwrap().y = 30.0;
        w.tank_mut(1).unwrap().x = 200.0;
        w.tank_mut(1).unwrap().y = 30.0;
        w.tank_mut(2).unwrap().x = 800.0;
        w.tank_mut(2).unwrap().y = 600.0;
        w.bullets.push(Bullet { x: 120.0, y: 30.0, vx: BULLET_SPEED, vy: 0.0, bounces: 0, owner: 0, team: 0 });
        for _ in 0..30 {
            w.step(0.016);
        }
        assert_eq!(w.tank(1).unwrap().hp, TANK_HP, "teammate must be immune");

        // Same lane, but the target is on the other team.
        let mut w = World::new_match(&specs, 3);
        w.tank_mut(0).unwrap().x = 100.0;
        w.tank_mut(0).unwrap().y = 30.0;
        w.tank_mut(1).unwrap().x = 800.0;
        w.tank_mut(1).unwrap().y = 600.0;
        w.tank_mut(2).unwrap().x = 200.0;
        w.tank_mut(2).unwrap().y = 30.0;
        w.bullets.push(Bullet { x: 120.0, y: 30.0, vx: BULLET_SPEED, vy: 0.0, bounces: 0, owner: 0, team: 0 });
        for _ in 0..30 {
            w.step(0.016);
        }
        assert_eq!(w.tank(2).unwrap().hp, TANK_HP - 1);
    }

    #[test]
    fn shield_blocks_damage() {
        let mut w = duel();
        w.tank_mut(1).unwrap().x = 200.0;
        w.tank_mut(1).unwrap().y = 30.0;
        w.tank_mut(1).unwrap().shield_t = 5.0;
        w.tank_mut(0).unwrap().y = 600.0;
        w.bullets.push(Bullet { x: 120.0, y: 30.0, vx: BULLET_SPEED, vy: 0.0, bounces: 0, owner: 0, team: 0 });
        for _ in 0..30 {
            w.step(0.016);
        }
        assert_eq!(w.tank(1).unwrap().hp, TANK_HP);
        assert!(w.bullets.is_empty(), "shield still absorbs the bullet");
    }

    #[test]
    fn pickups_apply_effects() {
        let mut t = Tank::new(0, 0, "x", 0.0, 0.0, 0.0, false);
        t.hp = 1;
        t.ammo = 0;
        t.reload = 1.0;
        World::apply_pickup(&mut t, PickupKind::Heal);
        World::apply_pickup(&mut t, PickupKind::Ammo);
        World::apply_pickup(&mut t, PickupKind::Speed);
        World::apply_pickup(&mut t, PickupKind::Rapid);
        World::apply_pickup(&mut t, PickupKind::Shield);
        assert_eq!(t.hp, 2);
        assert_eq!(t.ammo, MAX_AMMO);
        assert!(!t.reloading());
        assert!(t.speed() > TANK_SPEED);
        assert!(t.cooldown_len() < FIRE_COOLDOWN);
        assert!(t.shield_t > 0.0);
    }

    #[test]
    fn pickups_spawn_on_free_ground_and_are_collected() {
        let mut w = duel();
        for _ in 0..(20 * 60) {
            w.step(0.016);
            w.events.clear();
            // keep the match alive and tanks parked
            for t in w.tanks.iter_mut() {
                t.held = false;
            }
            assert!(w.pickups.len() <= MAX_PICKUPS);
            for p in &w.pickups {
                assert!(!w.obstacles.iter().any(|o| o.kind != ObstacleKind::Mud && circle_rect(p.x, p.y, PICKUP_R, o).is_some()));
            }
        }
        assert!(!w.pickups.is_empty(), "something should have spawned");
        let p = w.pickups[0].clone();
        w.tank_mut(0).unwrap().x = p.x;
        w.tank_mut(0).unwrap().y = p.y;
        w.step(0.016);
        assert!(!w.pickups.iter().any(|q| q.id == p.id), "driving over it collects it");
        assert!(w.events.iter().any(|e| e.kind == EventKind::Pickup));
    }

    #[test]
    fn tanks_cannot_enter_obstacles_or_leave_arena() {
        let mut w = duel();
        let o = w.obstacles[0].clone();
        w.tank_mut(0).unwrap().x = o.x + o.w / 2.0;
        w.tank_mut(0).unwrap().y = o.y + o.h / 2.0;
        w.step(0.016);
        let t = w.tank(0).unwrap();
        assert!(circle_rect(t.x, t.y, TANK_R - 0.5, &o).is_none());
        w.tank_mut(0).unwrap().x = -500.0;
        w.step(0.016);
        assert!(w.tank(0).unwrap().x >= TANK_R);
    }

    #[test]
    fn game_ends_when_one_team_remains() {
        let mut w = duel();
        w.tank_mut(1).unwrap().alive = false;
        assert_eq!(w.phase, Phase::Playing);
        for _ in 0..200 {
            w.step(0.016);
        }
        assert_eq!(w.phase, Phase::GameOver);
        assert_eq!(w.winner, Some(0));
    }

    #[test]
    fn solo_world_does_not_end_immediately() {
        let mut w = World::new_match(&[spec(0, 0, false)], 1);
        for _ in 0..200 {
            w.step(0.016);
        }
        assert_eq!(w.phase, Phase::Playing);
    }

    #[test]
    fn ai_fights_and_game_terminates_or_stays_valid() {
        let specs = [spec(0, 0, true), spec(1, 1, true), spec(2, 1, true)];
        let mut w = World::new_match(&specs, 42);
        let mut shots = 0;
        for _ in 0..(90 * 60) {
            w.step(0.016);
            shots += w.events.iter().filter(|e| e.kind == EventKind::Fire).count();
            w.events.clear();
            for t in &w.tanks {
                assert!(t.x.is_finite() && t.y.is_finite());
                assert!(t.x >= 0.0 && t.x <= ARENA_W && t.y >= 0.0 && t.y <= ARENA_H);
            }
            if w.phase == Phase::GameOver {
                break;
            }
        }
        assert!(shots > 5, "AI should shoot (shots={shots})");
    }

    #[test]
    fn snapshot_roundtrip() {
        let specs = [spec(0, 0, false), spec(1, 1, false)];
        let mut a = World::new_match(&specs, 5);
        a.tank_mut(0).unwrap().hp = 2;
        a.tank_mut(0).unwrap().shield_t = 3.2;
        a.tank_mut(1).unwrap().alive = false;
        a.bullets.push(Bullet { x: 12.5, y: 99.0, vx: 0.0, vy: BULLET_SPEED, bounces: 1, owner: 0, team: 0 });
        a.pickups.push(Pickup { id: 4, x: 300.0, y: 200.0, kind: PickupKind::Rapid });
        let evs = [Event { kind: EventKind::Explode, x: 10.0, y: 20.0, a: 0.0 }];
        let msg = a.encode_state(&evs);

        let mut b = World::new_match(&specs, 99);
        let got = b.apply_state(&msg).expect("parse");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].kind, EventKind::Explode);
        assert_eq!(b.tank(0).unwrap().hp, 2);
        assert!((b.tank(0).unwrap().shield_t - 3.2).abs() < 0.11);
        assert!(!b.tank(1).unwrap().alive);
        assert_eq!(b.bullets.len(), 1);
        assert!((b.bullets[0].vy - BULLET_SPEED).abs() < 1.0);
        assert_eq!(b.pickups[0].kind, PickupKind::Rapid);
        assert!(b.apply_state("STATE:garbage").is_none());
    }

    #[test]
    fn team_spawns_are_on_their_own_side() {
        let specs = [spec(0, 0, false), spec(1, 0, false), spec(2, 1, false), spec(3, 1, false)];
        let w = World::new_match(&specs, 1);
        for t in &w.tanks {
            if t.team == 0 {
                assert!(t.x < 150.0);
            } else {
                assert!(t.x > 810.0);
            }
        }
    }

    fn drive_ctrl(throttle: f32, steer: f32, aim: f32) -> Control {
        Control { drive: true, throttle, steer, aim, ..Default::default() }
    }

    #[test]
    fn drive_throttle_and_steer_move_the_hull() {
        let mut w = duel();
        let (x0, a0) = (w.tank(0).unwrap().x, w.tank(0).unwrap().angle);
        w.tank_mut(0).unwrap().ctrl = drive_ctrl(1.0, 0.0, 0.0);
        for _ in 0..30 {
            w.step(0.016);
        }
        assert!(w.tank(0).unwrap().x > x0 + 20.0, "W drives forward");
        assert!((w.tank(0).unwrap().angle - a0).abs() < 1e-4, "no steering, no turning");
        let x1 = w.tank(0).unwrap().x;
        w.tank_mut(0).unwrap().ctrl = drive_ctrl(-1.0, 0.0, 0.0);
        for _ in 0..30 {
            w.step(0.016);
        }
        assert!(w.tank(0).unwrap().x < x1, "S reverses");
        let a1 = w.tank(0).unwrap().angle;
        w.tank_mut(0).unwrap().ctrl = drive_ctrl(0.0, 1.0, 0.0);
        for _ in 0..30 {
            w.step(0.016);
        }
        assert!(w.tank(0).unwrap().angle > a1 + 0.5, "steer turns the hull");
    }

    #[test]
    fn drive_reverse_is_slower_than_forward() {
        let mut f = duel();
        let mut r = duel();
        f.tank_mut(0).unwrap().ctrl = drive_ctrl(1.0, 0.0, 0.0);
        r.tank_mut(0).unwrap().ctrl = drive_ctrl(-1.0, 0.0, 0.0);
        for w in [&mut f, &mut r] {
            w.tank_mut(0).unwrap().x = 500.0;
            w.tank_mut(0).unwrap().y = ARENA_H - 40.0; // clear lane below all the cover
        }
        for _ in 0..20 {
            f.step(0.016);
            r.step(0.016);
        }
        let fwd = f.tank(0).unwrap().x - 500.0;
        let back = 500.0 - r.tank(0).unwrap().x;
        assert!(fwd > 0.0 && back > 0.0, "forward moves +x, reverse moves -x (fwd={fwd}, back={back})");
        assert!(fwd > back * 1.4, "reverse is slower (fwd={fwd}, back={back})");
    }

    #[test]
    fn turret_aims_independently_of_hull_and_fires_that_way() {
        let mut w = duel();
        w.tank_mut(0).unwrap().ctrl = Control { drive: true, aim: 1.0, ..Default::default() };
        for _ in 0..60 {
            w.step(0.016);
        }
        let t = w.tank(0).unwrap();
        assert!((t.turret - 1.0).abs() < 0.01, "turret slewed to the aim angle");
        assert!(t.angle.abs() < 1e-4, "hull did not move");
        w.tank_mut(0).unwrap().ctrl.fire = true;
        w.step(0.016);
        let b = &w.bullets[0];
        assert!((b.vy.atan2(b.vx) - 1.0).abs() < 0.01, "bullet follows the turret, not the hull");
    }

    #[test]
    fn turret_slews_at_a_limited_rate() {
        let mut w = duel();
        w.tank_mut(0).unwrap().ctrl = Control { drive: true, aim: 3.0, ..Default::default() };
        w.step(0.016);
        assert!(w.tank(0).unwrap().turret < 0.2, "cannot snap instantly");
    }

    #[test]
    fn held_fire_autofires_until_the_magazine_is_empty_then_reloads() {
        let mut w = duel();
        w.tank_mut(0).unwrap().y = 600.0; // keep clear of the other tank's lane
        w.tank_mut(1).unwrap().y = 40.0;
        w.tank_mut(0).unwrap().ctrl = Control { drive: true, fire: true, aim: 0.0, ..Default::default() };
        let mut shots = 0;
        for _ in 0..90 {
            w.step(0.016);
            shots += w.events.iter().filter(|e| e.kind == EventKind::Fire).count();
            w.events.clear();
            w.bullets.clear();
        }
        assert_eq!(shots, MAX_AMMO as usize, "exactly one magazine before the reload starts");
        assert!(w.tank(0).unwrap().reloading());
    }

    #[test]
    fn boost_is_faster_burns_stamina_and_locks_when_empty() {
        let mut a = duel();
        let mut b = duel();
        a.tank_mut(0).unwrap().ctrl = drive_ctrl(1.0, 0.0, 0.0);
        b.tank_mut(0).unwrap().ctrl = Control { boost: true, ..drive_ctrl(1.0, 0.0, 0.0) };
        for _ in 0..20 {
            a.step(0.016);
            b.step(0.016);
        }
        assert!(b.tank(0).unwrap().x > a.tank(0).unwrap().x + 10.0, "boost is faster");
        assert!(b.tank(0).unwrap().stamina < 1.0);

        // hold boost until empty, in a roomy lane
        let mut w = duel();
        w.tank_mut(0).unwrap().y = 600.0;
        w.tank_mut(0).unwrap().angle = 0.0;
        w.tank_mut(0).unwrap().ctrl = Control { boost: true, steer: 0.0, ..drive_ctrl(1.0, 0.0, 0.0) };
        let mut min = 1.0f32;
        for _ in 0..80 {
            w.step(0.016);
            let t = w.tank_mut(0).unwrap();
            if t.x > 800.0 {
                t.x = 100.0;
            }
            min = min.min(t.stamina);
        }
        assert!(min < 0.05, "stamina ran out (min={min})");
        assert!(w.tank(0).unwrap().stamina < 0.5, "and is not instantly boosting again");
        w.tank_mut(0).unwrap().ctrl = drive_ctrl(0.0, 0.0, 0.0);
        for _ in 0..400 {
            w.step(0.016);
        }
        assert!(w.tank(0).unwrap().stamina > 0.99, "stamina regenerates");
    }

    #[test]
    fn manual_reload_refills_the_magazine() {
        let mut w = duel();
        w.tank_mut(0).unwrap().ammo = 2;
        w.tank_mut(0).unwrap().ctrl = Control { drive: true, reload: true, ..Default::default() };
        w.step(0.016);
        assert!(w.tank(0).unwrap().reloading());
        w.tank_mut(0).unwrap().ctrl.reload = false;
        for _ in 0..120 {
            w.step(0.016);
        }
        assert_eq!(w.tank(0).unwrap().ammo, MAX_AMMO);
    }

    #[test]
    fn switching_back_to_classic_snaps_the_turret_to_the_hull() {
        let mut w = duel();
        w.tank_mut(0).unwrap().ctrl = Control { drive: true, aim: 2.0, ..Default::default() };
        for _ in 0..60 {
            w.step(0.016);
        }
        w.tank_mut(0).unwrap().ctrl = Control::default();
        w.step(0.016);
        let t = w.tank(0).unwrap();
        assert!((t.turret - t.angle).abs() < 1e-4);
    }

    #[test]
    fn control_roundtrips_and_rejects_garbage() {
        let c = Control { drive: true, held: false, steer: -1.0, throttle: 0.5, fire: true, boost: true, reload: false, aim: 2.25, use_item: true };
        assert_eq!(Control::decode(&c.encode()), Some(c));
        assert_eq!(Control::decode("1"), Some(Control::classic(true)));
        assert_eq!(Control::decode("0"), Some(Control::classic(false)));
        assert_eq!(Control::decode("1,0,9.0,-9.0,0,0,0,0.0").map(|c| (c.steer, c.throttle)), Some((1.0, -1.0)), "clamped");
        assert!(Control::decode("nonsense").is_none());
        assert!(Control::decode("1,0,x,0,0,0,0,0").is_none());
        assert!(Control::decode("1,0,NaN,0,0,0,0,0").is_none());
    }

    #[test]
    fn tanks_have_mass_and_heavier_ones_are_slower_to_move() {
        let reach = |kind: u8| {
            let mut w = duel();
            w.tank_mut(0).unwrap().kind = kind;
            w.tank_mut(0).unwrap().ctrl = Control { drive: true, throttle: 1.0, ..Default::default() };
            w.step(0.02);
            let first = w.tank(0).unwrap().vfwd;
            for _ in 0..100 {
                w.step(0.02);
            }
            (first, w.tank(0).unwrap().vfwd, stats(kind).speed)
        };
        let (f0, v0, top0) = reach(0);
        assert!(f0 < top0 * 0.3, "does not jump to full speed: {f0}");
        assert!(v0 > top0 * 0.95, "gets there: {v0}");
        let (fh, _, toph) = reach(2);
        assert!(fh / toph < f0 / top0, "heavy tank starts slower");
        // letting go coasts for a moment instead of stopping dead
        let mut w = duel();
        w.tank_mut(0).unwrap().ctrl = Control { drive: true, throttle: 1.0, ..Default::default() };
        for _ in 0..60 {
            w.step(0.02);
        }
        w.tank_mut(0).unwrap().ctrl = Control { drive: true, ..Default::default() };
        w.step(0.02);
        assert!(w.tank(0).unwrap().vfwd > 5.0);
    }

    #[test]
    fn slow_frames_do_not_change_where_a_shot_goes() {
        // Same shot on the Facility floor at 120 fps and at 20 fps: identical bounce points,
        // and both follow the aim line.
        for angle in [0.3f32, 0.9, 2.2, -0.7, -2.4] {
            let mut ends = Vec::new();
            for dt in [1.0 / 120.0, 0.05] {
                let mut w = World::build(&[spec(0, 0, false), spec(1, 1, false)], 1, false, 2);
                w.tank_mut(1).unwrap().x = 1400.0;
                w.tank_mut(1).unwrap().y = 780.0;
                let (x, y) = (w.tank(0).unwrap().x, w.tank(0).unwrap().y);
                let (pts, _) = w.trace_shot(x, y, angle, 0);
                let (c, s) = (angle.cos(), angle.sin());
                w.bullets.push(Bullet { x: x + c * 26.0, y: y + s * 26.0, vx: c * BULLET_SPEED, vy: s * BULLET_SPEED, bounces: 0, owner: 0, team: 0 });
                let mut seen = 0;
                for _ in 0..(1.2 / dt) as usize {
                    w.step(dt);
                    seen = seen.max(w.bullets.first().map_or(0, |b| b.bounces));
                }
                ends.push((seen, pts.len()));
            }
            assert_eq!(ends[0].0, ends[1].0, "angle {angle}: bounces differ with frame rate {ends:?}");
        }
    }

    #[test]
    fn trace_shot_follows_bounces_and_flags_enemy_hits() {
        let w = duel();
        // Straight along the top lane: bounces off the far wall and comes back.
        let (pts, hit) = w.trace_shot(100.0, 20.0, 0.0, 0);
        assert!(!hit);
        assert!(pts.len() >= 3, "start, bounce(s), end: {pts:?}");
        assert!(pts.iter().any(|p| p.0 > ARENA_W - 10.0), "reaches the far wall");
        // Aimed straight at the enemy tank along a clear lane (the middle is
        // blocked by the central rock).
        let mut w = duel();
        let lane = (30..770)
            .step_by(5)
            .map(|y| y as f32)
            .find(|&y| !w.obstacles.iter().any(|o| o.solid_tank() && y + 30.0 > o.y && y - 30.0 < o.y + o.h))
            .expect("a clear lane exists");
        w.tank_mut(0).unwrap().y = lane;
        w.tank_mut(1).unwrap().y = lane;
        let (pts, hit) = w.trace_shot(90.0, lane, 0.0, 0);
        assert!(hit, "line ends on the enemy");
        assert_eq!(pts.len(), 2, "no bounces on the way: {pts:?}");
        assert!(pts.last().unwrap().0 > ARENA_W - 160.0);
        // The same shot is not flagged when the target is a teammate.
        w.tank_mut(1).unwrap().team = 0;
        let (_, hit) = w.trace_shot(90.0, lane, 0.0, 0);
        assert!(!hit, "teammates are passed through");
    }

    #[test]
    fn snapshot_carries_turret_and_stamina() {
        let specs = [spec(0, 0, false), spec(1, 1, false)];
        let mut a = World::new_match(&specs, 5);
        a.tank_mut(0).unwrap().turret = 1.25;
        a.tank_mut(0).unwrap().stamina = 0.4;
        let msg = a.encode_state(&[]);
        let mut b = World::new_match(&specs, 9);
        b.apply_state(&msg).expect("parse");
        assert!((b.tank(0).unwrap().turret - 1.25).abs() < 0.01);
        assert!((b.tank(0).unwrap().stamina - 0.4).abs() < 0.01);
    }

    #[test]
    fn layout_is_symmetric_and_keeps_spawns_clear() {
        let obs = default_obstacles();
        for o in &obs {
            assert!(o.x >= 0.0 && o.y >= 0.0 && o.x + o.w <= ARENA_W && o.y + o.h <= ARENA_H, "{o:?} inside the arena");
            if o.solid_tank() {
                assert!(o.x > 160.0 && o.x + o.w < ARENA_W - 160.0, "spawn lanes clear: {o:?}");
            }
            let m = (ARENA_W - o.x - o.w, o.y);
            assert!(obs.iter().any(|q| q.kind == o.kind && (q.x - m.0).abs() < 0.5 && (q.y - m.1).abs() < 0.5), "mirror of {o:?}");
        }
        // solid pieces never overlap each other
        let solid: Vec<_> = obs.iter().filter(|o| o.solid_tank()).collect();
        for (i, a) in solid.iter().enumerate() {
            for b in solid.iter().skip(i + 1) {
                let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn foundry_is_symmetric_with_clear_bases_and_team_gates() {
        let obs = foundry_obstacles();
        for o in &obs {
            assert!(o.x >= 0.0 && o.y >= 0.0 && o.x + o.w <= ARENA_W && o.y + o.h <= ARENA_H, "{o:?} inside the arena");
            if o.solid_tank() {
                assert!(o.x > 200.0 && o.x + o.w < ARENA_W - 200.0, "bases clear: {o:?}");
            }
            let m = (ARENA_W - o.x - o.w, o.y);
            assert!(obs.iter().any(|q| q.kind == o.kind && (q.x - m.0).abs() < 0.5 && (q.y - m.1).abs() < 0.5), "mirror of {o:?}");
        }
        let solid: Vec<_> = obs.iter().filter(|o| o.solid_tank()).collect();
        for (i, a) in solid.iter().enumerate() {
            for b in solid.iter().skip(i + 1) {
                let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
        // every gate sits on a housing and its muzzle is in the open
        for g in foundry_gates() {
            assert!(obs.iter().any(|o| g.x > o.x && g.x < o.x + o.w && g.y > o.y && g.y < o.y + o.h && o.kind == ObstacleKind::Block), "housing for {g:?}");
            let (mx, my) = (g.x + g.angle.cos() * 34.0, g.y + g.angle.sin() * 34.0);
            assert!(obs.iter().all(|o| !(mx > o.x && mx < o.x + o.w && my > o.y && my < o.y + o.h && o.solid_bullet())), "muzzle clear {g:?}");
        }
    }

    #[test]
    fn gates_fire_on_a_rhythm_and_spare_their_own_team() {
        let mut w = World::new_match(&[PlayerSpec { id: 0, name: "a".into(), team: 0, ai: false, kind: 0 }, PlayerSpec { id: 1, name: "b".into(), team: 1, ai: false, kind: 0 }], 1);
        w.obstacles.clear();
        w.gates = vec![Gate { x: 300.0, y: 400.0, angle: 0.0, team: 0, period: 2.0, timer: 1.5 }];
        // blue (team 0, the gate's own) stands in the line of fire, red further along
        w.tank_mut(0).unwrap().x = 500.0;
        w.tank_mut(0).unwrap().y = 400.0;
        w.tank_mut(1).unwrap().x = 800.0;
        w.tank_mut(1).unwrap().y = 400.0;
        assert!(!w.gates[0].charging());
        for _ in 0..16 {
            w.step(0.05);
        }
        assert!(w.gates[0].charging(), "the barrel glows before the volley");
        for _ in 0..16 {
            w.step(0.05);
        }
        assert!(!w.bullets.is_empty(), "a shot left the gate");
        for _ in 0..40 {
            w.step(0.05);
        }
        assert_eq!(w.tank(0).unwrap().hp, w.tank(0).unwrap().max_hp(), "own gate never hurts its team");
        assert!(w.tank(1).unwrap().hp < w.tank(1).unwrap().max_hp(), "the enemy is hit");
    }

    #[test]
    fn ponds_block_tanks_but_not_bullets_and_mud_slows() {
        let pond = Obstacle { x: 400.0, y: 300.0, w: 100.0, h: 100.0, kind: ObstacleKind::Pond };
        let mud = Obstacle { x: 600.0, y: 300.0, w: 100.0, h: 100.0, kind: ObstacleKind::Mud };
        let mut w = duel();
        w.obstacles = vec![pond, mud];
        // a bullet flies straight over the pond
        let mut b = Bullet { x: 390.0, y: 350.0, vx: BULLET_SPEED, vy: 0.0, bounces: 0, owner: 9, team: 0 };
        for _ in 0..30 {
            World::bounce(&w.obstacles, &mut b);
            b.x += b.vx * 0.01;
        }
        assert!(b.vx > 0.0 && b.x > 500.0, "bullet passes over water");
        // a tank pushed into the pond is shoved back out
        {
            let t = w.tank_mut(0).unwrap();
            t.x = 450.0;
            t.y = 350.0;
        }
        w.collide_tanks();
        let t = w.tank(0).unwrap();
        assert!(!(t.x > 400.0 && t.x < 500.0 && t.y > 300.0 && t.y < 400.0), "tank left the water: ({}, {})", t.x, t.y);
        // mud slows
        {
            let t = w.tank_mut(1).unwrap();
            t.x = 650.0;
            t.y = 350.0;
        }
        w.collide_tanks();
        assert!(w.tank(1).unwrap().mud);
        assert!(w.tank(1).unwrap().speed() < TANK_SPEED * 0.6);
    }

    #[test]
    fn tank_classes_have_their_own_stats() {
        let mut specs = [spec(0, 0, false), spec(1, 1, false)];
        specs[0].kind = 2;
        specs[1].kind = 1;
        let w = World::new_match(&specs, 3);
        let (h, s) = (w.tank(0).unwrap(), w.tank(1).unwrap());
        assert_eq!((h.hp, h.max_hp()), (5, 5));
        assert_eq!((s.hp, s.max_hp()), (2, 2));
        assert!(s.speed() > h.speed());
        let mut g = Tank::new(5, 0, "g", 100.0, 100.0, 0.0, false);
        g.set_kind(3);
        assert_eq!((g.ammo, g.max_ammo()), (8, 8));
        assert!(g.cooldown_len() < Tank::new(6, 0, "n", 0.0, 0.0, 0.0, false).cooldown_len());
        g.set_kind(99);
        assert_eq!(g.kind, 0, "unknown kinds fall back to standard");
    }
}
