// Pure model of the Dyson Cube Project ray receiver and its shared sphere (slices 1–2).
//
// This file is both the standalone Cargo library and the injected
// `crate::game::dysoncubeproject` module. Every number comes from the mod's own
// `Config.java`, and every rule from the class named beside it; `FINDINGS.md`
// records the file each one was read from.

use std::collections::BTreeMap;

/// The multiblock's footprint, from `RayReceiverControllerBlock.MULTIBLOCK_STRUCTURE`
/// (`new MultiblockStructure(3, 6, 3, SHAPE)`).
pub const SIZE_X: i32 = 3;
pub const SIZE_Y: i32 = 6;
pub const SIZE_Z: i32 = 3;

/// `Config.MAX_SOLAR_PANELS`: the most sails a sphere may hold.
pub const MAX_SOLAR_PANELS: i32 = 50_000_000;
/// `Config.BEAM_TO_SOLAR_PANEL_RATIO`: sails one beam supports.
pub const BEAM_TO_SOLAR_PANEL_RATIO: i32 = 6;
/// `Config.POWER_PER_SAIL`: FE one sail makes each tick.
pub const POWER_PER_SAIL: i32 = 20;
/// `Config.RAY_RECEIVER_EXTRACT_POWER`: FE a receiver pulls and pushes each tick.
pub const RAY_RECEIVER_EXTRACT_POWER: i32 = 50_000_000;
/// `Config.RAY_RECEIVER_POWER_BUFFER`: the receiver's own buffer.
pub const RAY_RECEIVER_POWER_BUFFER: i32 = 100_000_000;

/// Vanilla's `Level.isRaining` threshold on `getRainLevel`.
const RAIN_LEVEL_RAINING: f32 = 0.2;
/// A tick count in a day; vanilla's `Level.TICKS_PER_DAY`.
const TICKS_PER_DAY: i64 = 24_000;
/// The first tick of the night, where `Level.isDay` stops holding.
const NIGHT_START: i64 = 12_000;

/// A block box, as `MultiblockStructure.getAABB` bounds the structure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    pub min: [i32; 3],
    pub max: [i32; 3],
}

impl Volume {
    /// The box's size in blocks, one per axis.
    #[must_use]
    pub fn size(&self) -> [i32; 3] {
        [
            self.max[0] - self.min[0] + 1,
            self.max[1] - self.min[1] + 1,
            self.max[2] - self.min[2] + 1,
        ]
    }
}

/// A cell that stops the structure from forming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub pos: [i32; 3],
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "the block at {}, {}, {} is in the way",
            self.pos[0], self.pos[1], self.pos[2]
        )
    }
}

impl std::error::Error for Blocked {}

/// Vanilla's `BlockState.isAir`: the three air blocks.
#[must_use]
pub fn is_air(name: &str) -> bool {
    matches!(
        name,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

/// The box a controller at `anchor` reserves: it sits at the bottom-centre of
/// the footprint (`MultiblockStructure.validateSpace`).
#[must_use]
pub fn volume(anchor: [i32; 3]) -> Volume {
    let half_x = SIZE_X / 2;
    let half_z = SIZE_Z / 2;
    Volume {
        min: [anchor[0] - half_x, anchor[1], anchor[2] - half_z],
        max: [
            anchor[0] - half_x + SIZE_X - 1,
            anchor[1] + SIZE_Y - 1,
            anchor[2] - half_z + SIZE_Z - 1,
        ],
    }
}

/// `MultiblockStructure.validateSpace`: every cell of the box must be air,
/// the controller's own cell included. `is_air` is asked per position.
///
/// # Errors
/// The first cell that is not air, bottom layer first.
pub fn validate_space(
    is_air: impl Fn([i32; 3]) -> bool,
    anchor: [i32; 3],
) -> Result<Volume, Blocked> {
    let volume = volume(anchor);
    for y in volume.min[1]..=volume.max[1] {
        for x in volume.min[0]..=volume.max[0] {
            for z in volume.min[2]..=volume.max[2] {
                let pos = [x, y, z];
                if !is_air(pos) {
                    return Err(Blocked { pos });
                }
            }
        }
    }
    Ok(volume)
}

/// The placeholder blocks `RayReceiverControllerBlock.setPlacedBy` writes, in
/// its order and without its one repeat: the four sides of the base, four
/// above the controller, and the 3×3 ring at y + 2.
#[must_use]
pub fn structure_positions(anchor: [i32; 3]) -> [[i32; 3]; 16] {
    let at = |dx: i32, dy: i32, dz: i32| [anchor[0] + dx, anchor[1] + dy, anchor[2] + dz];
    [
        at(-1, 0, 0),
        at(1, 0, 0),
        at(0, 0, -1),
        at(0, 0, 1),
        at(0, 1, 0),
        at(0, 2, 0),
        at(0, 3, 0),
        at(0, 4, 0),
        at(-1, 2, -1),
        at(-1, 2, 0),
        at(-1, 2, 1),
        at(0, 2, -1),
        at(0, 2, 1),
        at(1, 2, -1),
        at(1, 2, 0),
        at(1, 2, 1),
    ]
}

/// `world/DysonSphereStructure.java`: one sphere's progress and its reservoir.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sphere {
    pub beams: i32,
    pub solar_panels: i32,
    pub stored_power: i32,
    pub last_consumed_power: i32,
}

impl Sphere {
    /// An empty sphere.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `getMaxSolarPanels`: the sails the sphere's beams support.
    #[must_use]
    pub fn max_solar_panels(&self) -> i32 {
        MAX_SOLAR_PANELS.min(self.beams.saturating_mul(BEAM_TO_SOLAR_PANEL_RATIO))
    }

    /// `getMaxBeams`: the beams a full sphere needs, rounded up as upstream does.
    #[must_use]
    pub fn max_beams(&self) -> i32 {
        // `Math.ceil(MAX / ratio)`, as upstream rounds up.
        (MAX_SOLAR_PANELS + BEAM_TO_SOLAR_PANEL_RATIO - 1) / BEAM_TO_SOLAR_PANEL_RATIO
    }

    /// `getProgress`: the share of `MAX_SOLAR_PANELS` the sphere holds, 0 to 1.
    #[must_use]
    pub fn progress(&self) -> f64 {
        f64::from(self.solar_panels) / f64::from(MAX_SOLAR_PANELS)
    }

    /// `setBeams`, clamped to `0..=max_beams`. Answers what it holds now.
    pub fn set_beams(&mut self, value: i32) -> i32 {
        self.beams = value.clamp(0, self.max_beams());
        self.beams
    }

    /// `setSolarPanels`, clamped to `0..=max_solar_panels`.
    pub fn set_solar_panels(&mut self, value: i32) -> i32 {
        self.solar_panels = value.clamp(0, self.max_solar_panels());
        self.solar_panels
    }

    /// `increaseBeams`, clamped the same way.
    pub fn add_beams(&mut self, delta: i32) -> i32 {
        self.set_beams(self.beams.saturating_add(delta))
    }

    /// `increaseSolarPanels`, clamped the same way.
    pub fn add_solar_panels(&mut self, delta: i32) -> i32 {
        self.set_solar_panels(self.solar_panels.saturating_add(delta))
    }

    /// What one tick of the sphere makes: `sails * POWER_PER_SAIL`.
    #[must_use]
    pub fn generation_per_tick(&self) -> i32 {
        self.solar_panels.saturating_mul(POWER_PER_SAIL)
    }

    /// `generatePower`: the reservoir refills to one tick of output, never more.
    pub fn generate_power(&mut self) {
        self.last_consumed_power = 0;
        let generation = self.generation_per_tick();
        self.stored_power = generation.min(self.stored_power.saturating_add(generation));
    }

    /// `extractPower`: what the sphere gives of `amount`, and what it keeps.
    pub fn extract_power(&mut self, amount: i32) -> i32 {
        let extracted = amount.max(0).min(self.stored_power.max(0));
        self.stored_power -= extracted;
        self.last_consumed_power = self.last_consumed_power.saturating_add(extracted);
        extracted
    }
}

/// The level's spheres, as `DysonSphereProgressSavedData` keeps them: one map of
/// spheres by id, and one of the players subscribed to a sphere. Upstream's saved
/// data lives once per level; here it is the level's `SPHERES` attachment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spheres {
    /// `spheres`: the sphere id to its progress and reservoir.
    pub spheres: BTreeMap<String, Sphere>,
    /// `subscribedPlayers`: a player's UUID to the sphere they subscribed to.
    pub subscribed: BTreeMap<String, String>,
}

impl Spheres {
    /// No spheres and no subscriptions.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `getSubscribedFor`: the sphere this player reads, their own UUID when they
    /// subscribed to none.
    #[must_use]
    pub fn sphere_for(&self, player: &str) -> String {
        self.subscribed
            .get(player)
            .cloned()
            .unwrap_or_else(|| player.to_owned())
    }

    /// `getSpheres().computeIfAbsent(...)` plus a subscription: a controller's
    /// `setPlacedBy` creates the sphere it will feed and remembers the player is on it.
    pub fn subscribe(&mut self, player: &str, sphere: &str) {
        self.spheres.entry(sphere.to_owned()).or_default();
        self.set_subscribed(player, sphere);
    }

    /// `subscribedPlayers.put(player, sphere)`: the GUI's subscribe message. It maps
    /// the player only — the sphere appears when a controller is placed by them.
    pub fn set_subscribed(&mut self, player: &str, sphere: &str) {
        self.subscribed.insert(player.to_owned(), sphere.to_owned());
    }

    /// `subscribedPlayers.remove(player)`: the GUI's unsubscribe message (`"-"`),
    /// which returns the player to their own UUID.
    pub fn unsubscribe(&mut self, player: &str) {
        self.subscribed.remove(player);
    }

    /// The sphere with this id, when one exists.
    #[must_use]
    pub fn sphere(&self, id: &str) -> Option<&Sphere> {
        self.spheres.get(id)
    }

    /// The sphere with this id, created empty when absent (`computeIfAbsent`).
    pub fn sphere_mut(&mut self, id: &str) -> &mut Sphere {
        self.spheres.entry(id.to_owned()).or_default()
    }

    /// `DysonCubeProject`'s level tick: every sphere refills its reservoir once.
    pub fn generate(&mut self) {
        for sphere in self.spheres.values_mut() {
            sphere.generate_power();
        }
    }

    /// `DysonSphereStructure.extractPower` on one sphere.
    pub fn extract(&mut self, id: &str, amount: i32) -> i32 {
        self.sphere_mut(id).extract_power(amount)
    }

    /// `/dysoncubeproject set beams <sphere> <value>`, clamped to the sphere's ceiling.
    pub fn set_beams(&mut self, id: &str, value: i32) -> i32 {
        self.sphere_mut(id).set_beams(value)
    }

    /// `/dysoncubeproject set panels <sphere> <value>`, clamped to what its beams support.
    pub fn set_panels(&mut self, id: &str, value: i32) -> i32 {
        self.sphere_mut(id).set_solar_panels(value)
    }

    /// `/dysoncubeproject add beams <sphere> <delta>`, clamped the same way.
    pub fn add_beams(&mut self, id: &str, delta: i32) -> i32 {
        self.sphere_mut(id).add_beams(delta)
    }

    /// `/dysoncubeproject add panels <sphere> <delta>`, clamped the same way.
    pub fn add_panels(&mut self, id: &str, delta: i32) -> i32 {
        self.sphere_mut(id).add_solar_panels(delta)
    }
}

/// Java's `UUID.toString()` for the `u128` (`PlayerRef::uuid`) a sphere is keyed by:
/// eight, four, four, four and twelve lowercase hex digits. It is the string upstream's
/// saved data keys a sphere by (`player.getStringUUID()`).
#[must_use]
pub fn uuid_text(value: u128) -> String {
    let high = (value >> 64) as u64;
    let low = value as u64;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        high >> 32,
        (high >> 16) & 0xffff,
        high & 0xffff,
        low >> 48,
        low & 0x0000_ffff_ffff_ffff
    )
}

/// The world facts the receiver's tick reads: `Level.isDay`, `Level.isRaining`,
/// `Level.canSeeSky(pos.above())` and the dimension generation runs in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky {
    /// The Overworld: the only level whose tick generates sphere power.
    pub overworld: bool,
    /// `native_day_time`.
    pub day_time: i64,
    /// `native_weather().0`, the rain level.
    pub rain: f32,
    /// Nothing solid above the machine but its own shell (`open_to_sky`).
    pub open_to_sky: bool,
}

impl Sky {
    /// `Level.isDay`: the first half of a day, and never in a fixed-time level.
    #[must_use]
    pub fn is_day(&self) -> bool {
        self.overworld && self.day_time.rem_euclid(TICKS_PER_DAY) < NIGHT_START
    }

    /// `Level.isRaining`.
    #[must_use]
    pub fn is_raining(&self) -> bool {
        self.rain > RAIN_LEVEL_RAINING
    }

    /// `Level.canSeeSky(pos.above())`, as `open_to_sky` answers it.
    #[must_use]
    pub fn sees_sky(&self) -> bool {
        self.open_to_sky
    }

    /// Whether this tick's conditions let the receiver pull from its sphere.
    #[must_use]
    pub fn harvests(&self) -> bool {
        self.overworld && self.is_day() && !self.is_raining() && self.sees_sky()
    }

    /// `EMRailEjectorBlockEntity.canIncrease`'s world gates: day, no rain, the sky
    /// above it, and the sun away from the horizon (`time > 10 && time < 350`).
    #[must_use]
    pub fn ejects(&self) -> bool {
        let angle = sun_angle(self.day_time);
        self.overworld
            && self.is_day()
            && !self.is_raining()
            && self.sees_sky()
            && angle > 10.0
            && angle < 350.0
    }
}

/// Whether the machine sees the sky: the column above it, from `anchor[1] + 1`
/// up to `top`, is clear — with the machine's own shell skipped. `blocks_motion`
/// is vanilla's `MOTION_BLOCKING` for a cell (a collision box, or a fluid).
pub fn open_to_sky(blocks_motion: impl Fn([i32; 3]) -> bool, anchor: [i32; 3], top: i32) -> bool {
    open_to_sky_of(Machine::Receiver, blocks_motion, anchor, top)
}

/// [`open_to_sky`] for either machine: its own shell is transparent to it, and
/// anything else that blocks motion (or holds a fluid) shadows it.
pub fn open_to_sky_of(
    machine: Machine,
    blocks_motion: impl Fn([i32; 3]) -> bool,
    anchor: [i32; 3],
    top: i32,
) -> bool {
    let shell = machine.shell(anchor);
    (anchor[1] + 1..top).all(|y| {
        let pos = [anchor[0], y, anchor[2]];
        // The machine's own shell is transparent to its own controller; anything
        // else that blocks movement (or holds a fluid) shadows it.
        shell.contains(&pos) || !blocks_motion(pos)
    })
}

/// The receiver's own buffer, the int `energy` in its saved compound (API 142).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buffer {
    pub energy: i32,
}

impl Buffer {
    /// A buffer holding `energy`, clamped to the receiver's capacity.
    #[must_use]
    pub fn new(energy: i32) -> Self {
        Self {
            energy: energy.clamp(0, RAY_RECEIVER_POWER_BUFFER),
        }
    }

    /// The room left before the buffer is full.
    #[must_use]
    pub fn room(&self) -> i32 {
        RAY_RECEIVER_POWER_BUFFER.saturating_sub(self.energy)
    }

    /// Fills up to `amount`, answering what went in.
    pub fn insert(&mut self, amount: i32) -> i32 {
        let taken = amount.max(0).min(self.room());
        self.energy += taken;
        taken
    }

    /// The most this tick may hand to the block below, `min(extract rate, held)`.
    #[must_use]
    pub fn offer_down(&self) -> i32 {
        self.energy.min(RAY_RECEIVER_EXTRACT_POWER)
    }

    /// Takes what the block below accepted, never more than the buffer holds.
    pub fn take_down(&mut self, accepted: i32) -> i32 {
        let taken = accepted.max(0).min(self.energy);
        self.energy -= taken;
        taken
    }
}

/// `RayReceiverBlockEntity.serverTick`'s pull, without the world: what the buffer
/// takes from the sphere when the sky allows. Generation is not here — upstream runs
/// it once per level tick for every sphere (`Spheres::generate`), not per receiver, or
/// two receivers on one sphere would double its output.
pub fn harvest(buffer: &mut Buffer, sphere: &mut Sphere, sky: Sky) -> i32 {
    if !sky.harvests() {
        return 0;
    }
    let took = sphere.extract_power(RAY_RECEIVER_EXTRACT_POWER.min(buffer.room()));
    buffer.insert(took);
    took
}

/// What `/dysoncubeproject set|add` changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stat {
    Beams,
    Panels,
}

/// One `/dysoncubeproject` line, parsed into what it does to a sphere.
///
/// Not named `Command`: the SDK exports a `Command` type, and a local type of the same
/// name makes `cargo horizon-mod fits --build <other>` resolve the wrong one (it then
/// reports the API's `Command` as built with a literal).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SphereOp {
    /// Our own readout of a controller: upstream's GUI addon as a line.
    Status { pos: [i32; 3] },
    /// `set beams|panels <sphere> <value>`.
    Set {
        stat: Stat,
        sphere: String,
        value: i32,
    },
    /// `add beams|panels <sphere> <delta>`.
    Add {
        stat: Stat,
        sphere: String,
        value: i32,
    },
    /// Our operator form: fill a controller's FE buffer at `pos` with `value`,
    /// clamped to that machine's capacity. Upstream has no command for this; it is
    /// the in-game source the pin's content does not provide.
    Energy { pos: [i32; 3], value: i32 },
    /// `subscribe <sphere>`: the GUI subscribe button's message, which reads that
    /// sphere from now on.
    Subscribe { sphere: String },
    /// `unsubscribe`: the GUI unsubscribe button's message (`"-"`), which returns
    /// the player to their own sphere.
    Unsubscribe,
}

/// Why a line is not a command of this mod's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineError {
    /// Another command: the mod leaves it alone.
    NotOurs,
    /// Ours, but not one of its forms.
    BadUsage,
}

/// What a refused command answers with (upstream has no usage line).
pub const USAGE: &str = "Usage: /dysoncubeproject status <x> <y> <z>, set|add beams|panels <sphere> <value>, energy <x> <y> <z> <value>, subscribe <sphere> | unsubscribe";

pub fn parse_command(words: &[&str]) -> Result<SphereOp, LineError> {
    let Some((head, rest)) = words.split_first() else {
        return Err(LineError::NotOurs);
    };
    if *head != "dysoncubeproject" {
        return Err(LineError::NotOurs);
    }
    match rest {
        ["status", x, y, z] => Ok(SphereOp::Status {
            pos: parse_pos([*x, *y, *z])?,
        }),
        ["set", stat, sphere, value] => change(Change::Set, stat, sphere, value),
        ["add", stat, sphere, value] => change(Change::Add, stat, sphere, value),
        ["energy", x, y, z, value] => Ok(SphereOp::Energy {
            pos: parse_pos([*x, *y, *z])?,
            value: value.parse().map_err(|_| LineError::BadUsage)?,
        }),
        ["subscribe", sphere] => {
            if sphere.is_empty() {
                return Err(LineError::BadUsage);
            }
            Ok(SphereOp::Subscribe {
                sphere: (*sphere).to_owned(),
            })
        }
        ["unsubscribe"] => Ok(SphereOp::Unsubscribe),
        _ => Err(LineError::BadUsage),
    }
}

/// Which of upstream's two mutating forms a line is.
#[derive(Clone, Copy)]
enum Change {
    Set,
    Add,
}

fn parse_pos([x, y, z]: [&str; 3]) -> Result<[i32; 3], LineError> {
    Ok([
        x.parse().map_err(|_| LineError::BadUsage)?,
        y.parse().map_err(|_| LineError::BadUsage)?,
        z.parse().map_err(|_| LineError::BadUsage)?,
    ])
}

fn change(change: Change, stat: &str, sphere: &str, value: &str) -> Result<SphereOp, LineError> {
    let stat = match stat {
        "beams" => Stat::Beams,
        "panels" => Stat::Panels,
        _ => return Err(LineError::BadUsage),
    };
    if sphere.is_empty() {
        return Err(LineError::BadUsage);
    }
    let value: i32 = value.parse().map_err(|_| LineError::BadUsage)?;
    Ok(match change {
        Change::Set => SphereOp::Set {
            stat,
            sphere: sphere.to_owned(),
            value,
        },
        Change::Add => SphereOp::Add {
            stat,
            sphere: sphere.to_owned(),
            value,
        },
    })
}

// --- the EM Rail Ejector (slice 3) -------------------------------------------------------

/// The ejector's multiblock footprint, from `EMRailEjectorControllerBlock.MULTIBLOCK_STRUCTURE`
/// (`new MultiblockStructure(3, 3, 3, SHAPE)`).
pub const EJECTOR_SIZE: i32 = 3;
/// `Config.RAIL_EJECTOR_POWER_BUFFER`: the ejector's own FE buffer.
pub const RAIL_EJECTOR_POWER_BUFFER: i32 = 400_000;
/// `Config.RAIL_EJECTOR_CONSUME`: FE one ramp-up step costs a tick, before squaring.
pub const RAIL_EJECTOR_CONSUME: i32 = 40;
/// The progress bar's length (`new ProgressBarComponent(45, 21, 120)`).
pub const EJECTOR_PROGRESS_TICKS: i32 = 120;
/// Ticks a shot costs afterwards (`this.cooldown = 30`).
pub const EJECTOR_COOLDOWN_TICKS: i32 = 30;
/// The ramp-up cap (`Math.min(this.rampupAmount + 1, 64)`).
pub const EJECTOR_MAX_RAMPUP: i32 = 64;
/// The input slot's limit, one stack.
pub const INPUT_SLOT_LIMIT: i32 = 64;
/// How many FE one menu data unit is worth. Data slots are 16-bit on the wire
/// as vanilla's are, so the 400,000 FE buffer is published in kFE (400 at
/// most) instead of wrapping past 32,767.
pub const MENU_POWER_SCALE: i32 = 1_000;

/// The two multiblock controllers this package declares. `MultiblockStructure`
/// is the same class for both; only the size and the written shell differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    /// `RayReceiverControllerBlock`: a 3×6×3 box.
    Receiver,
    /// `EMRailEjectorControllerBlock`: a 3×3×3 box.
    Ejector,
}

impl Machine {
    /// The structure's size, `new MultiblockStructure(sizeX, sizeY, sizeZ, …)`.
    #[must_use]
    pub fn size(self) -> [i32; 3] {
        match self {
            Self::Receiver => [SIZE_X, SIZE_Y, SIZE_Z],
            Self::Ejector => [EJECTOR_SIZE; 3],
        }
    }

    /// The box the controller at `anchor` reserves (`MultiblockStructure.validateSpace`).
    #[must_use]
    pub fn volume(self, anchor: [i32; 3]) -> Volume {
        let [size_x, size_y, size_z] = self.size();
        let half_x = size_x / 2;
        let half_z = size_z / 2;
        Volume {
            min: [anchor[0] - half_x, anchor[1], anchor[2] - half_z],
            max: [
                anchor[0] - half_x + size_x - 1,
                anchor[1] + size_y - 1,
                anchor[2] - half_z + size_z - 1,
            ],
        }
    }

    /// The placeholder cells the controller writes around itself, in its
    /// `setPlacedBy` order.
    #[must_use]
    pub fn shell(self, anchor: [i32; 3]) -> Vec<[i32; 3]> {
        match self {
            Self::Receiver => structure_positions(anchor).to_vec(),
            Self::Ejector => ejector_structure_positions(anchor).to_vec(),
        }
    }

    /// The FE buffer the machine's controller declares (`Config.RAY_RECEIVER_POWER_BUFFER`
    /// / `Config.RAIL_EJECTOR_POWER_BUFFER`).
    #[must_use]
    pub fn energy_capacity(self) -> i32 {
        match self {
            Self::Receiver => RAY_RECEIVER_POWER_BUFFER,
            Self::Ejector => RAIL_EJECTOR_POWER_BUFFER,
        }
    }

    /// What an operator's `energy <pos> <value>` leaves in the buffer: the value
    /// clamped to `0..=capacity`, as the block entity's own reads clamp it.
    #[must_use]
    pub fn clamp_energy(self, value: i32) -> i32 {
        value.clamp(0, self.energy_capacity())
    }
}

/// `MultiblockStructure.validateSpace` for either machine: every cell of the box
/// must be air, the controller's own cell included.
///
/// # Errors
/// The first cell that is not air, bottom layer first.
pub fn validate_space_of(
    machine: Machine,
    is_air: impl Fn([i32; 3]) -> bool,
    anchor: [i32; 3],
) -> Result<Volume, Blocked> {
    let volume = machine.volume(anchor);
    for y in volume.min[1]..=volume.max[1] {
        for x in volume.min[0]..=volume.max[0] {
            for z in volume.min[2]..=volume.max[2] {
                let pos = [x, y, z];
                if !is_air(pos) {
                    return Err(Blocked { pos });
                }
            }
        }
    }
    Ok(volume)
}

/// The placeholder blocks `EMRailEjectorControllerBlock.setPlacedBy` writes: the
/// 3×3 ring of its base layer without the controller, then the two cells above it.
#[must_use]
pub fn ejector_structure_positions(anchor: [i32; 3]) -> [[i32; 3]; 10] {
    let at = |dx: i32, dy: i32, dz: i32| [anchor[0] + dx, anchor[1] + dy, anchor[2] + dz];
    [
        at(-1, 0, -1),
        at(-1, 0, 0),
        at(-1, 0, 1),
        at(0, 0, -1),
        at(0, 0, 1),
        at(1, 0, -1),
        at(1, 0, 0),
        at(1, 0, 1),
        at(0, 1, 0),
        at(0, 2, 0),
    ]
}

/// One of the four sphere component items, `DysonComponentItem(solarSail, beam)`
/// as `DCPContent` builds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    SolarSail,
    SolarSailPackage,
    Beam,
    BeamPackage,
}

impl Component {
    /// The four, in the jar's registration order.
    pub const ALL: [Self; 4] = [
        Self::SolarSail,
        Self::SolarSailPackage,
        Self::Beam,
        Self::BeamPackage,
    ];

    /// The registry id the jar gives it.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::SolarSail => "dysoncubeproject:solar_sail",
            Self::SolarSailPackage => "dysoncubeproject:solar_sail_package",
            Self::Beam => "dysoncubeproject:beam",
            Self::BeamPackage => "dysoncubeproject:beam_package",
        }
    }

    /// What one adds to its sphere, as (sails, beams).
    #[must_use]
    pub fn gain(self) -> (i32, i32) {
        match self {
            Self::SolarSail => (1, 0),
            Self::SolarSailPackage => (8, 0),
            Self::Beam => (0, 1),
            Self::BeamPackage => (0, 4),
        }
    }

    /// The index the ejector's saved slot stores it as.
    #[must_use]
    pub fn index(self) -> i32 {
        match self {
            Self::SolarSail => 0,
            Self::SolarSailPackage => 1,
            Self::Beam => 2,
            Self::BeamPackage => 3,
        }
    }

    /// From its saved index, when it is one of the four.
    #[must_use]
    pub fn from_index(index: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.index() == index)
    }
}

/// The input slot's stack: which component, and how many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub component: Component,
    pub count: i32,
}

/// One tick's outcome of the ejector's bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot {
    /// Nothing progressed (no input, no sky, a cooldown, a cap).
    Idle,
    /// The bar moved and is not full yet.
    Progressing,
    /// The bar finished: what one shot added to the sphere.
    Fired { beams: i32, sails: i32 },
}

/// `EMRailEjectorBlockEntity` without the world: its buffer, its one input slot,
/// the progress bar, the ramp-up and the cooldown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ejector {
    /// The int `energy` in its saved compound (API 142).
    pub energy: i32,
    /// The input slot (`InventoryComponent("input", …, 1)`).
    pub input: Option<Input>,
    /// The bar, `0..=120`.
    pub progress: i32,
    /// What the next shot uses (`rampupAmount`, `0..=64`; upstream starts at 0).
    pub rampup: i32,
    /// Ticks before the next shot may start.
    pub cooldown: i32,
}

impl Ejector {
    /// A fresh ejector: no power, no input, upstream's zeroed counters.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The buffer, clamped to `RAIL_EJECTOR_POWER_BUFFER`.
    #[must_use]
    pub fn energy(&self) -> i32 {
        self.energy.clamp(0, RAIL_EJECTOR_POWER_BUFFER)
    }

    /// The ejector menu's data slots (`ContainerData`): the bar's progress and
    /// the buffer in kFE ([`MENU_POWER_SCALE`]), the two values
    /// `data/dysoncubeproject/horizon/menu/em_railejector_controller.json`
    /// declares.
    #[must_use]
    pub fn menu_data(&self) -> [i32; 2] {
        [self.progress, self.energy() / MENU_POWER_SCALE]
    }

    /// Puts up to `amount` into the buffer, answering what went in.
    pub fn insert_energy(&mut self, amount: i32) -> i32 {
        let room = RAIL_EJECTOR_POWER_BUFFER.saturating_sub(self.energy());
        let went = amount.max(0).min(room);
        self.energy = self.energy().saturating_add(went);
        went
    }

    /// The menu slot's stack: the input as one component and its count.
    #[must_use]
    pub fn stack(&self) -> Option<(Component, i32)> {
        self.input
            .map(|input| (input.component, input.count.clamp(0, INPUT_SLOT_LIMIT)))
    }

    /// Loads the menu slot from the container's stack: one component kind, at
    /// most one stack; none or an empty count is an empty slot.
    pub fn load_stack(&mut self, stack: Option<(Component, i32)>) {
        self.input = stack.and_then(|(component, count)| {
            let count = count.clamp(0, INPUT_SLOT_LIMIT);
            (count > 0).then_some(Input { component, count })
        });
    }

    /// Puts up to `count` of `component` into the input slot: one kind per slot,
    /// up to a stack. Answers what went in.
    pub fn insert_item(&mut self, component: Component, count: i32) -> i32 {
        if count <= 0 {
            return 0;
        }
        match &mut self.input {
            Some(input) if input.component == component => {
                let went = count
                    .min(INPUT_SLOT_LIMIT.saturating_sub(input.count))
                    .max(0);
                input.count += went;
                went
            }
            Some(_) => 0,
            None => {
                let went = count.min(INPUT_SLOT_LIMIT);
                self.input = Some(Input {
                    component,
                    count: went,
                });
                went
            }
        }
    }

    /// What one tick costs the buffer at this ramp-up: `rampup² × 40`.
    #[must_use]
    pub fn energy_per_tick(&self) -> i32 {
        self.rampup
            .saturating_mul(self.rampup)
            .saturating_mul(RAIL_EJECTOR_CONSUME)
    }

    /// `canIncrease`, without its ramp-up side effect: the slot has a component,
    /// the sky allows a shot, the sphere has room, and the buffer can pay.
    #[must_use]
    pub fn can_progress(&self, sky: Sky, sphere: &Sphere) -> bool {
        if self.cooldown > 0 {
            return false;
        }
        let Some(input) = &self.input else {
            return false;
        };
        if !sky.ejects() || sphere.progress() >= 1.0 {
            return false;
        }
        let (sails, beams) = input.component.gain();
        if sails > 0 && sphere.solar_panels.saturating_add(sails) > sphere.max_solar_panels() {
            return false;
        }
        if beams > 0 && sphere.beams >= sphere.max_beams() {
            return false;
        }
        if self.rampup > 1 && self.energy() < self.energy_per_tick() {
            return false;
        }
        true
    }

    /// One server tick of the bar: `serverTick`'s progress branch, `onTickWork`
    /// (the buffer's cost) and `onFinishWork` (the shot and the ramp-up).
    pub fn tick(&mut self, sky: Sky, sphere: &mut Sphere) -> Shot {
        let shot = if self.can_progress(sky, sphere) {
            let cost = self.energy_per_tick();
            self.energy = self.energy().saturating_sub(cost);
            self.progress += 1;
            if self.progress >= EJECTOR_PROGRESS_TICKS {
                self.progress = 0;
                self.finish(sphere)
            } else {
                Shot::Progressing
            }
        } else {
            // `canIncrease` false and `canReset` true: the bar starts over; a ramp-up
            // step that could not afford its shot falls back to one item.
            if self.cooldown == 0 && self.rampup > 1 && self.energy() < self.energy_per_tick() {
                self.rampup = 1;
            }
            self.progress = 0;
            Shot::Idle
        };
        if self.cooldown > 0 {
            self.cooldown -= 1;
        }
        shot
    }

    /// `onFinishWork`: up to `rampup` input items are consumed, each adding its
    /// component's sails and beams to the sphere; the cooldown and the next
    /// ramp-up follow.
    fn finish(&mut self, sphere: &mut Sphere) -> Shot {
        let mut reset = false;
        let mut added_beams = 0;
        let mut added_sails = 0;
        for _ in 0..self.rampup {
            match self.input.as_mut() {
                Some(input) if input.count > 0 => {
                    input.count -= 1;
                    let (sails, beams) = input.component.gain();
                    let before_beams = sphere.beams;
                    sphere.add_beams(beams);
                    added_beams += sphere.beams - before_beams;
                    let before_sails = sphere.solar_panels;
                    sphere.add_solar_panels(sails);
                    added_sails += sphere.solar_panels - before_sails;
                }
                _ => reset = true,
            }
        }
        if self.input.as_ref().is_some_and(|input| input.count <= 0) {
            self.input = None;
        }
        self.cooldown = EJECTOR_COOLDOWN_TICKS;
        self.rampup = if reset {
            1
        } else {
            (self.rampup + 1).min(EJECTOR_MAX_RAMPUP)
        };
        Shot::Fired {
            beams: added_beams,
            sails: added_sails,
        }
    }
}

/// `getTimeOfDay(1f) * 360f`: the sun's angle in degrees over the day.
#[must_use]
pub fn sun_angle(day_time: i64) -> f64 {
    (day_time.rem_euclid(TICKS_PER_DAY) as f64) * 360.0 / (TICKS_PER_DAY as f64)
}

// --- the sphere-percentage advancements (slice 6) ---------------------------------------

/// The six milestones of the jar's advancement tree, the numbers its files are
/// named by (`data/dysoncubeproject/advancement/main/em_railejector_controller/<n>.json`).
pub const MILESTONES: [i32; 6] = [5, 15, 25, 50, 75, 100];

/// How often the milestones are published: `DysonCubeProject`'s `gameTime % 200`.
pub const PUBLISH_PERIOD: i64 = 200;

/// The mod's trigger for one milestone. Upstream's criterion is
/// `minecraft:impossible`, awarded from code; a mod may not fire a `minecraft:`
/// trigger at the pin, so each milestone names a trigger of this mod's own.
#[must_use]
pub fn milestone_trigger(threshold: i32) -> String {
    format!("dysoncubeproject:sphere_percentage_{threshold}")
}

/// The milestones a sphere at `progress_percent` has reached, in order:
/// upstream's `progress >= amount` for each amount.
#[must_use]
pub fn milestones_reached(progress_percent: f64) -> Vec<i32> {
    MILESTONES
        .into_iter()
        .filter(|threshold| progress_percent >= f64::from(*threshold))
        .collect()
}

/// Whether this level tick publishes: upstream's `getGameTime() % 200 == 0`.
#[must_use]
pub fn publishes_at(game_time: i64) -> bool {
    game_time.rem_euclid(PUBLISH_PERIOD) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn air_at(_pos: [i32; 3]) -> bool {
        true
    }

    fn noon() -> Sky {
        Sky {
            overworld: true,
            day_time: 6_000,
            rain: 0.0,
            open_to_sky: true,
        }
    }

    #[test]
    fn an_empty_volume_forms() {
        let volume = validate_space(air_at, [100, 140, 0]).expect("all air forms");
        assert_eq!(volume.min, [99, 140, -1]);
        assert_eq!(volume.max, [101, 145, 1]);
        assert_eq!(volume.size(), [3, 6, 3]);
    }

    #[test]
    fn a_block_in_the_volume_refuses() {
        let blocked = [100, 143, 0];
        let answer = validate_space(|pos| pos != blocked, [100, 140, 0]);
        assert_eq!(answer, Err(Blocked { pos: blocked }));
        assert_eq!(
            answer.unwrap_err().to_string(),
            "the block at 100, 143, 0 is in the way"
        );
    }

    #[test]
    fn the_controller_cell_itself_must_be_air() {
        let anchor = [100, 140, 0];
        assert_eq!(
            validate_space(|pos| pos != anchor, anchor),
            Err(Blocked { pos: anchor }),
            "upstream validates the cell the controller goes in"
        );
    }

    #[test]
    fn a_block_outside_the_volume_does_not_refuse() {
        let anchor = [100, 140, 0];
        let outside = [102, 140, 0];
        assert!(validate_space(|pos| pos != outside, anchor).is_ok());
        let above = [100, 146, 0];
        assert!(validate_space(|pos| pos != above, anchor).is_ok());
    }

    #[test]
    fn the_sixteen_structure_blocks() {
        let anchor = [100, 140, 0];
        let positions = structure_positions(anchor);
        let unique: std::collections::BTreeSet<_> = positions.iter().collect();
        assert_eq!(unique.len(), 16, "upstream writes 17 and repeats one");
        let volume = volume(anchor);
        for pos in positions {
            assert!(
                (volume.min[0]..=volume.max[0]).contains(&pos[0])
                    && (volume.min[1]..=volume.max[1]).contains(&pos[1])
                    && (volume.min[2]..=volume.max[2]).contains(&pos[2]),
                "{pos:?} is outside the 3x6x3 box"
            );
            assert_ne!(pos, anchor, "the controller keeps its own cell");
        }
        assert_eq!(positions[0], [99, 140, 0]);
        assert_eq!(positions[4], [100, 141, 0]);
        assert_eq!(positions[15], [101, 142, 1]);
    }

    #[test]
    fn beams_set_the_sail_ceiling() {
        let mut sphere = Sphere::new();
        assert_eq!(sphere.max_solar_panels(), 0, "no beams, no sails");
        sphere.set_beams(10);
        assert_eq!(sphere.max_solar_panels(), 60);
        sphere.set_beams(sphere.max_beams());
        assert_eq!(sphere.max_solar_panels(), MAX_SOLAR_PANELS);
    }

    #[test]
    fn a_full_sphere_needs_ceiled_beams() {
        let sphere = Sphere::new();
        assert_eq!(sphere.max_beams(), 8_333_334);
        assert!(sphere.max_beams() * BEAM_TO_SOLAR_PANEL_RATIO >= MAX_SOLAR_PANELS);
    }

    #[test]
    fn set_beams_clamps_both_ends() {
        let mut sphere = Sphere::new();
        assert_eq!(sphere.set_beams(-5), 0);
        assert_eq!(sphere.set_beams(12), 12);
        assert_eq!(sphere.set_beams(i32::MAX), 8_333_334);
    }

    #[test]
    fn sails_stop_at_what_the_beams_support() {
        let mut sphere = Sphere::new();
        sphere.set_beams(10);
        assert_eq!(sphere.set_solar_panels(100), 60);
        assert_eq!(sphere.set_solar_panels(-1), 0);
        sphere.set_beams(sphere.max_beams());
        assert_eq!(sphere.set_solar_panels(i32::MAX), MAX_SOLAR_PANELS);
    }

    #[test]
    fn adding_moves_within_the_same_ceiling() {
        let mut sphere = Sphere::new();
        assert_eq!(sphere.add_beams(1), 1);
        assert_eq!(sphere.add_solar_panels(6), 6);
        assert_eq!(sphere.add_solar_panels(100), 6);
        assert_eq!(sphere.add_solar_panels(-100), 0);
        assert_eq!(sphere.add_beams(i32::MAX), 8_333_334);
    }

    #[test]
    fn progress_is_sails_over_the_hard_cap() {
        let mut sphere = Sphere::new();
        assert!((sphere.progress() - 0.0).abs() < f64::EPSILON);
        sphere.set_beams(sphere.max_beams());
        sphere.set_solar_panels(MAX_SOLAR_PANELS / 2);
        assert!((sphere.progress() - 0.5).abs() < 1e-9);
        sphere.set_solar_panels(MAX_SOLAR_PANELS);
        assert!((sphere.progress() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn one_sail_makes_twenty_a_tick() {
        let mut sphere = Sphere::new();
        sphere.set_beams(1);
        sphere.set_solar_panels(6);
        assert_eq!(sphere.generation_per_tick(), 120);
    }

    #[test]
    fn generating_refills_to_exactly_one_tick() {
        let mut sphere = Sphere::new();
        sphere.set_beams(1);
        sphere.set_solar_panels(6);
        sphere.generate_power();
        assert_eq!(sphere.stored_power, 120);
        sphere.generate_power();
        assert_eq!(sphere.stored_power, 120, "never more than one tick");
        sphere.stored_power = 0;
        sphere.generate_power();
        assert_eq!(sphere.stored_power, 120);
    }

    #[test]
    fn generating_resets_the_consumed_meter() {
        let mut sphere = Sphere::new();
        sphere.set_beams(1);
        sphere.set_solar_panels(6);
        sphere.generate_power();
        sphere.extract_power(50);
        assert_eq!(sphere.last_consumed_power, 50);
        sphere.generate_power();
        assert_eq!(sphere.last_consumed_power, 0);
    }

    #[test]
    fn extracting_takes_what_the_sphere_holds() {
        let mut sphere = Sphere::new();
        sphere.set_beams(1);
        sphere.set_solar_panels(6);
        sphere.generate_power();
        assert_eq!(sphere.extract_power(RAY_RECEIVER_EXTRACT_POWER), 120);
        assert_eq!(sphere.stored_power, 0);
        assert_eq!(
            sphere.extract_power(120),
            0,
            "an empty sphere gives nothing"
        );
        assert_eq!(sphere.last_consumed_power, 120);
    }

    #[test]
    fn day_is_the_first_half_of_the_day() {
        let mut sky = noon();
        for time in [0, 1, 6_000, 11_999] {
            sky.day_time = time;
            assert!(sky.is_day(), "t={time} is day");
        }
        for time in [12_000, 18_000, 23_999] {
            sky.day_time = time;
            assert!(!sky.is_day(), "t={time} is night");
        }
        sky.day_time = 24_000;
        assert!(sky.is_day(), "the clock wraps");
        sky.day_time = -18_000;
        assert!(sky.is_day(), "a negative clock wraps to noon");
        sky.day_time = -6_000;
        assert!(!sky.is_day(), "a negative clock wraps to night");
    }

    #[test]
    fn only_the_overworld_harvests() {
        let mut sky = noon();
        assert!(sky.harvests());
        sky.overworld = false;
        assert!(!sky.is_day(), "a fixed-time level has no day");
        assert!(!sky.harvests());
    }

    #[test]
    fn rain_stops_the_harvest() {
        let mut sky = noon();
        sky.rain = 0.1;
        assert!(!sky.is_raining());
        assert!(sky.harvests());
        sky.rain = 0.2;
        assert!(!sky.is_raining(), "vanilla's threshold is above 0.2");
        sky.rain = 0.5;
        assert!(sky.is_raining());
        assert!(!sky.harvests());
    }

    #[test]
    fn a_roof_stops_the_harvest() {
        let mut sky = noon();
        sky.open_to_sky = false;
        assert!(!sky.sees_sky());
        assert!(!sky.harvests());
        sky.open_to_sky = true;
        assert!(sky.harvests());
    }

    #[test]
    fn the_machines_own_shell_does_not_shadow_it() {
        let anchor = [100, 180, 0];
        let shell = structure_positions(anchor);
        let open = open_to_sky(|pos| shell.contains(&pos), anchor, anchor[1] + 60);
        assert!(
            open,
            "the placeholders above the controller are its own shell"
        );
    }

    #[test]
    fn the_literal_upstream_check_could_never_open() {
        // `RayReceiverBlockEntity.serverTick` asks `canSeeSky(pos.above())`, and
        // `setPlacedBy` writes a placeholder into exactly that cell. A literal
        // column check is therefore false for ever: this is the defect the port
        // fixes by skipping the machine's own shell (`../../notes.md`).
        let anchor = [100, 180, 0];
        let shell = structure_positions(anchor);
        let literal =
            (anchor[1] + 1..anchor[1] + 60).all(|y| !shell.contains(&[anchor[0], y, anchor[2]]));
        assert!(
            !literal,
            "the cell above the controller is its own shell, so canSeeSky is false"
        );
    }

    #[test]
    fn a_stone_beside_the_column_does_not_stop_the_sky() {
        let anchor = [100, 180, 0];
        let shell = structure_positions(anchor);
        let stone = [101, 181, 0];
        assert!(!shell.contains(&stone));
        assert!(open_to_sky(
            |pos| pos == stone || shell.contains(&pos),
            anchor,
            anchor[1] + 60
        ));
    }

    #[test]
    fn a_roof_above_the_shell_stops_the_sky() {
        let anchor = [100, 180, 0];
        let shell = structure_positions(anchor);
        let roof = [100, 185, 0];
        assert!(!shell.contains(&roof));
        assert!(!open_to_sky(
            |pos| pos == roof || shell.contains(&pos),
            anchor,
            anchor[1] + 60
        ));
    }

    #[test]
    fn the_scan_starts_above_the_controller_and_stops_at_the_top() {
        let anchor = [100, 180, 0];
        assert!(open_to_sky(|pos| pos == anchor, anchor, anchor[1] + 60));
        assert!(open_to_sky(
            |pos| pos[1] >= anchor[1] + 40,
            anchor,
            anchor[1] + 40
        ));
    }

    #[test]
    fn a_hundred_sails_fill_the_buffer_at_two_thousand_a_tick() {
        let mut spheres = Spheres::new();
        let id = "10000000-0000-0000-0000-000000000001";
        spheres.set_beams(id, 17);
        spheres.set_panels(id, 100);
        let mut buffer = Buffer::default();
        for _ in 0..100 {
            spheres.generate();
            let sphere = spheres.sphere_mut(id);
            assert_eq!(harvest(&mut buffer, sphere, noon()), 2_000);
        }
        assert_eq!(buffer.energy, 200_000);
    }

    #[test]
    fn the_extraction_rate_caps_at_fifty_million() {
        let mut spheres = Spheres::new();
        let id = "sponge";
        spheres.set_beams(id, Sphere::new().max_beams());
        spheres.set_panels(id, MAX_SOLAR_PANELS);
        let mut buffer = Buffer::default();
        spheres.generate();
        let sphere = spheres.sphere_mut(id);
        assert_eq!(
            harvest(&mut buffer, sphere, noon()),
            RAY_RECEIVER_EXTRACT_POWER
        );
        assert_eq!(buffer.energy, 50_000_000);
        assert_eq!(
            sphere.stored_power, 950_000_000,
            "the rest waits in the reservoir"
        );
    }

    #[test]
    fn the_buffer_stops_at_its_capacity() {
        let mut spheres = Spheres::new();
        let id = "sponge";
        spheres.set_beams(id, Sphere::new().max_beams());
        spheres.set_panels(id, MAX_SOLAR_PANELS);
        let mut buffer = Buffer::default();
        for _ in 0..3 {
            spheres.generate();
            harvest(&mut buffer, spheres.sphere_mut(id), noon());
        }
        assert_eq!(buffer.energy, RAY_RECEIVER_POWER_BUFFER);
        assert_eq!(
            harvest(&mut buffer, spheres.sphere_mut(id), noon()),
            0,
            "a full buffer takes nothing"
        );
        assert_eq!(buffer.energy, RAY_RECEIVER_POWER_BUFFER);
    }

    #[test]
    fn night_generates_but_a_receiver_fills_nothing() {
        let mut spheres = Spheres::new();
        let id = "night";
        spheres.set_beams(id, 1);
        spheres.set_panels(id, 6);
        spheres.generate();
        assert_eq!(
            spheres.sphere(id).expect("the sphere exists").stored_power,
            120,
            "upstream generates at night too"
        );
        let mut buffer = Buffer::default();
        let mut sky = noon();
        sky.day_time = 18_000;
        assert_eq!(harvest(&mut buffer, spheres.sphere_mut(id), sky), 0);
        assert_eq!(buffer.energy, 0);
        assert_eq!(
            spheres.sphere(id).expect("the sphere exists").stored_power,
            120
        );
    }

    #[test]
    fn a_fixed_time_level_harvests_nothing() {
        let mut spheres = Spheres::new();
        let id = "nether";
        spheres.set_beams(id, Sphere::new().max_beams());
        spheres.set_panels(id, MAX_SOLAR_PANELS);
        spheres.generate();
        let mut buffer = Buffer::default();
        let mut sky = noon();
        sky.overworld = false;
        assert_eq!(harvest(&mut buffer, spheres.sphere_mut(id), sky), 0);
        assert_eq!(buffer.energy, 0);
    }

    #[test]
    fn an_empty_sphere_makes_nothing() {
        let mut spheres = Spheres::new();
        let mut buffer = Buffer::default();
        spheres.generate();
        assert_eq!(harvest(&mut buffer, spheres.sphere_mut("empty"), noon()), 0);
        assert_eq!(buffer.energy, 0);
    }

    #[test]
    fn harvesting_pulls_without_generating() {
        // With the sphere shared, generation is the level tick's job: a receiver that
        // also generated would multiply the sphere's output by its receiver count.
        let mut sphere = Sphere::new();
        sphere.set_beams(17);
        sphere.set_solar_panels(100);
        let mut buffer = Buffer::default();
        assert_eq!(
            harvest(&mut buffer, &mut sphere, noon()),
            0,
            "nothing stored yet"
        );
        assert_eq!(sphere.stored_power, 0);
        sphere.generate_power();
        assert_eq!(harvest(&mut buffer, &mut sphere, noon()), 2_000);
        assert_eq!(buffer.energy, 2_000);
    }

    #[test]
    fn a_players_sphere_is_their_own_uuid_until_they_subscribe() {
        let mut spheres = Spheres::new();
        let player = "10000000-0000-0000-0000-0000000000aa";
        assert_eq!(spheres.sphere_for(player), player);
        spheres.subscribe(player, "shared-sphere");
        assert_eq!(spheres.sphere_for(player), "shared-sphere");
        assert_eq!(spheres.sphere_for("someone-else"), "someone-else");
    }

    #[test]
    fn subscribing_creates_one_sphere_and_remembers_it() {
        let mut spheres = Spheres::new();
        let player = "10000000-0000-0000-0000-0000000000aa";
        spheres.subscribe(player, "shared-sphere");
        assert_eq!(spheres.sphere("shared-sphere"), Some(&Sphere::new()));
        spheres.set_panels("shared-sphere", 0);
        spheres.subscribe(player, "shared-sphere");
        assert_eq!(
            spheres.spheres.len(),
            1,
            "subscribing again keeps the one sphere"
        );
        assert_eq!(spheres.subscribed.len(), 1);
    }

    #[test]
    fn a_subscription_message_maps_a_player_without_creating_a_sphere() {
        let mut spheres = Spheres::new();
        let player = "10000000-0000-0000-0000-0000000000aa";
        spheres.set_subscribed(player, "shared-sphere");
        assert_eq!(spheres.sphere_for(player), "shared-sphere");
        assert_eq!(
            spheres.sphere("shared-sphere"),
            None,
            "the GUI message only maps a player; the sphere appears when a controller is placed"
        );
    }

    #[test]
    fn unsubscribing_returns_a_player_to_their_own_uuid() {
        let mut spheres = Spheres::new();
        let player = "10000000-0000-0000-0000-0000000000aa";
        spheres.set_subscribed(player, "shared-sphere");
        spheres.unsubscribe(player);
        assert_eq!(spheres.sphere_for(player), player);
        assert!(spheres.subscribed.is_empty());
        // Removing a subscription that is not there changes nothing.
        spheres.unsubscribe(player);
        assert_eq!(spheres.sphere_for(player), player);
    }

    #[test]
    fn two_receivers_draw_from_one_reservoir() {
        let mut spheres = Spheres::new();
        let id = "shared-sphere";
        spheres.set_beams(id, 17);
        spheres.set_panels(id, 100);
        spheres.generate();
        let mut first = Buffer::default();
        let mut second = Buffer::default();
        // One tick's reservoir is 2,000 FE and the first receiver pulls it all, as two
        // receivers on one sphere do upstream.
        assert_eq!(harvest(&mut first, spheres.sphere_mut(id), noon()), 2_000);
        assert_eq!(harvest(&mut second, spheres.sphere_mut(id), noon()), 0);
        assert_eq!(first.energy, 2_000);
        assert_eq!(second.energy, 0);
        assert_eq!(
            spheres
                .sphere(id)
                .expect("the sphere exists")
                .last_consumed_power,
            2_000,
            "the shared reservoir records one tick of consumption"
        );
        // The next level tick refills it and the second receiver takes that tick.
        spheres.generate();
        assert_eq!(harvest(&mut second, spheres.sphere_mut(id), noon()), 2_000);
        assert_eq!(first.energy, 2_000, "the first was full of this tick");
    }

    #[test]
    fn spheres_are_independent_of_each_other() {
        let mut spheres = Spheres::new();
        spheres.set_beams("a", 10);
        spheres.set_panels("a", 60);
        spheres.set_beams("b", 1);
        assert_eq!(spheres.sphere("b").expect("b exists").solar_panels, 0);
        spheres.add_panels("a", 1);
        assert_eq!(spheres.sphere("a").expect("a exists").solar_panels, 60);
        assert_eq!(spheres.sphere("b").expect("b exists").solar_panels, 0);
    }

    #[test]
    fn every_sphere_generates_once_per_level_tick() {
        let mut spheres = Spheres::new();
        for (id, beams) in [("a", 1), ("b", 2), ("empty", 0)] {
            spheres.set_beams(id, beams);
        }
        spheres.set_panels("a", 6);
        spheres.set_panels("b", 12);
        spheres.generate();
        assert_eq!(spheres.sphere("a").expect("a").stored_power, 120);
        assert_eq!(spheres.sphere("b").expect("b").stored_power, 240);
        assert_eq!(spheres.sphere("empty").expect("empty").stored_power, 0);
    }

    #[test]
    fn the_store_sets_and_adds_by_id_with_the_ceilings() {
        let mut spheres = Spheres::new();
        assert_eq!(spheres.set_beams("new", 17), 17, "an unknown id is created");
        assert_eq!(spheres.set_panels("new", 100), 100);
        assert_eq!(spheres.set_panels("new", -1), 0);
        assert_eq!(spheres.add_beams("new", -100), 0);
        assert_eq!(spheres.add_beams("new", i32::MAX), 8_333_334);
        assert_eq!(spheres.set_beams("new", i32::MAX), 8_333_334);
        assert_eq!(spheres.set_panels("new", i32::MAX), MAX_SOLAR_PANELS);
    }

    #[test]
    fn a_uuid_reads_as_java_prints_it() {
        assert_eq!(
            uuid_text(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef),
            "01234567-89ab-cdef-0123-456789abcdef"
        );
        assert_eq!(uuid_text(0), "00000000-0000-0000-0000-000000000000");
        assert_eq!(uuid_text(u128::MAX), "ffffffff-ffff-ffff-ffff-ffffffffffff");
    }

    #[test]
    fn the_offer_down_is_capped_and_conserved() {
        let mut buffer = Buffer::new(60_000_000);
        assert_eq!(buffer.offer_down(), RAY_RECEIVER_EXTRACT_POWER);
        assert_eq!(buffer.take_down(0), 0);
        assert_eq!(buffer.energy, 60_000_000, "nothing accepted, nothing lost");
        assert_eq!(buffer.take_down(10_000_000), 10_000_000);
        assert_eq!(buffer.energy, 50_000_000);
        assert_eq!(
            buffer.take_down(i32::MAX),
            50_000_000,
            "never more than held"
        );
        assert_eq!(buffer.energy, 0);
    }

    #[test]
    fn a_small_buffer_offers_only_what_it_holds() {
        let buffer = Buffer::new(1_234);
        assert_eq!(buffer.offer_down(), 1_234);
    }

    #[test]
    fn status_parses_with_signed_coordinates() {
        assert_eq!(
            parse_command(&["dysoncubeproject", "status", "-3", "140", "12"]),
            Ok(SphereOp::Status { pos: [-3, 140, 12] })
        );
    }

    #[test]
    fn set_and_add_parse_each_stat_by_sphere() {
        let sphere = "01234567-89ab-cdef-0123-456789abcdef";
        assert_eq!(
            parse_command(&["dysoncubeproject", "set", "beams", sphere, "17"]),
            Ok(SphereOp::Set {
                stat: Stat::Beams,
                sphere: sphere.to_owned(),
                value: 17
            })
        );
        assert_eq!(
            parse_command(&["dysoncubeproject", "set", "panels", sphere, "100"]),
            Ok(SphereOp::Set {
                stat: Stat::Panels,
                sphere: sphere.to_owned(),
                value: 100
            })
        );
        assert_eq!(
            parse_command(&["dysoncubeproject", "add", "beams", sphere, "-1"]),
            Ok(SphereOp::Add {
                stat: Stat::Beams,
                sphere: sphere.to_owned(),
                value: -1
            })
        );
        assert_eq!(
            parse_command(&["dysoncubeproject", "add", "panels", sphere, "6"]),
            Ok(SphereOp::Add {
                stat: Stat::Panels,
                sphere: sphere.to_owned(),
                value: 6
            })
        );
    }

    #[test]
    fn the_energy_form_parses_a_position_and_a_value() {
        assert_eq!(
            parse_command(&["dysoncubeproject", "energy", "-3", "140", "12", "5000"]),
            Ok(SphereOp::Energy {
                pos: [-3, 140, 12],
                value: 5000
            })
        );
    }

    #[test]
    fn the_subscription_forms_parse() {
        assert_eq!(
            parse_command(&["dysoncubeproject", "subscribe", "shared"]),
            Ok(SphereOp::Subscribe {
                sphere: "shared".to_owned()
            })
        );
        assert_eq!(
            parse_command(&["dysoncubeproject", "unsubscribe"]),
            Ok(SphereOp::Unsubscribe)
        );
        assert_eq!(
            parse_command(&["dysoncubeproject", "subscribe", ""]),
            Err(LineError::BadUsage)
        );
        assert_eq!(
            parse_command(&["dysoncubeproject", "unsubscribe", "extra"]),
            Err(LineError::BadUsage)
        );
    }

    #[test]
    fn each_machine_clamps_an_operators_energy_to_its_own_capacity() {
        assert_eq!(
            Machine::Receiver.energy_capacity(),
            RAY_RECEIVER_POWER_BUFFER
        );
        assert_eq!(
            Machine::Ejector.energy_capacity(),
            RAIL_EJECTOR_POWER_BUFFER
        );
        assert_eq!(Machine::Ejector.clamp_energy(-7), 0);
        assert_eq!(Machine::Ejector.clamp_energy(100_000), 100_000);
        assert_eq!(
            Machine::Ejector.clamp_energy(i32::MAX),
            RAIL_EJECTOR_POWER_BUFFER
        );
        assert_eq!(
            Machine::Receiver.clamp_energy(i32::MAX),
            RAY_RECEIVER_POWER_BUFFER
        );
        assert_eq!(Machine::Receiver.clamp_energy(5_000), 5_000);
    }

    #[test]
    fn another_command_is_left_alone() {
        assert_eq!(
            parse_command(&["bigreactors", "status", "0", "0", "0"]),
            Err(LineError::NotOurs)
        );
        assert_eq!(parse_command(&[]), Err(LineError::NotOurs));
    }

    #[test]
    fn a_short_or_unknown_form_is_a_usage_error() {
        for words in [
            vec!["dysoncubeproject"],
            vec!["dysoncubeproject", "status"],
            vec!["dysoncubeproject", "status", "1", "2"],
            vec!["dysoncubeproject", "set", "beams", "1"],
            vec!["dysoncubeproject", "set", "sails", "sphere", "4"],
            vec!["dysoncubeproject", "add", "beams", "sphere", "many"],
            vec!["dysoncubeproject", "status", "1", "2", "x"],
            vec!["dysoncubeproject", "energy", "1", "2", "3"],
            vec!["dysoncubeproject", "energy", "1", "2", "3", "many"],
        ] {
            assert_eq!(parse_command(&words), Err(LineError::BadUsage), "{words:?}");
        }
    }

    #[test]
    fn a_trailing_word_is_a_usage_error() {
        assert_eq!(
            parse_command(&["dysoncubeproject", "status", "1", "2", "3", "4"]),
            Err(LineError::BadUsage)
        );
        assert_eq!(
            parse_command(&["dysoncubeproject", "set", "beams", "a", "1", "2"]),
            Err(LineError::BadUsage)
        );
        assert_eq!(
            parse_command(&["dysoncubeproject", "energy", "1", "2", "3", "4", "5"]),
            Err(LineError::BadUsage)
        );
    }

    #[test]
    fn the_buffer_clamps_what_it_is_given() {
        assert_eq!(Buffer::new(-5).energy, 0);
        assert_eq!(Buffer::new(i32::MAX).energy, RAY_RECEIVER_POWER_BUFFER);
        let mut buffer = Buffer::new(RAY_RECEIVER_POWER_BUFFER - 10);
        assert_eq!(buffer.insert(1_000), 10);
        assert_eq!(buffer.insert(1_000), 0);
    }

    // --- the EM Rail Ejector -------------------------------------------------

    fn daylight() -> Sky {
        Sky {
            overworld: true,
            day_time: 6_000,
            rain: 0.0,
            open_to_sky: true,
        }
    }

    /// Ticks until the bar fires once (a cooldown may still be running first).
    fn fire_once(ejector: &mut Ejector, sphere: &mut Sphere) -> Shot {
        for _ in 0..(EJECTOR_PROGRESS_TICKS + EJECTOR_COOLDOWN_TICKS + 2) {
            let shot = ejector.tick(daylight(), sphere);
            if matches!(shot, Shot::Fired { .. }) {
                return shot;
            }
        }
        panic!("no shot within one bar and one cooldown");
    }

    #[test]
    fn the_ejector_box_is_three_cubed_around_its_base_centre() {
        let volume = validate_space_of(Machine::Ejector, air_at, [100, 140, 0])
            .expect("an empty 3x3x3 forms");
        assert_eq!(volume.min, [99, 140, -1]);
        assert_eq!(volume.max, [101, 142, 1]);
        assert_eq!(volume.size(), [3, 3, 3]);
        assert_eq!(Machine::Receiver.volume([100, 140, 0]).size(), [3, 6, 3]);
        // The controller's own cell counts: a block there refuses.
        let blocked = [100, 140, 0];
        assert_eq!(
            validate_space_of(Machine::Ejector, |pos| pos != blocked, [100, 140, 0]),
            Err(Blocked { pos: blocked })
        );
    }

    #[test]
    fn the_ejector_writes_the_ten_placeholders_upstream_writes() {
        let positions = ejector_structure_positions([10, 20, 30]);
        assert_eq!(positions.len(), 10);
        for dx in -1..=1 {
            for dz in -1..=1 {
                let expected = [10 + dx, 20, 30 + dz];
                if (dx, dz) == (0, 0) {
                    assert!(!positions.contains(&expected), "the controller's own cell");
                } else {
                    assert!(
                        positions.contains(&expected),
                        "the base ring at {expected:?}"
                    );
                }
            }
        }
        assert!(positions.contains(&[10, 21, 30]));
        assert!(positions.contains(&[10, 22, 30]));
        assert_eq!(Machine::Ejector.shell([10, 20, 30]).len(), 10);
        assert_eq!(Machine::Receiver.shell([10, 20, 30]).len(), 16);
    }

    #[test]
    fn the_ejectors_own_shell_does_not_shadow_it() {
        let shell = ejector_structure_positions([0, 64, 0]);
        // Every shell cell blocks motion, yet the machine still sees the sky.
        assert!(open_to_sky_of(
            Machine::Ejector,
            |pos| shell.contains(&pos),
            [0, 64, 0],
            320
        ));
        // A block above the shell is not the shell, and shadows it.
        assert!(!open_to_sky_of(
            Machine::Ejector,
            |pos| shell.contains(&pos) || pos == [0, 67, 0],
            [0, 64, 0],
            320
        ));
    }

    #[test]
    fn the_component_items_carry_upstreams_values() {
        assert_eq!(Component::Beam.gain(), (0, 1));
        assert_eq!(Component::BeamPackage.gain(), (0, 4));
        assert_eq!(Component::SolarSail.gain(), (1, 0));
        assert_eq!(Component::SolarSailPackage.gain(), (8, 0));
        for one in Component::ALL {
            assert_eq!(Component::from_index(one.index()), Some(one));
            assert_eq!(
                one.id(),
                format!("dysoncubeproject:{}", one.id().split(':').nth(1).unwrap())
            );
        }
        assert_eq!(Component::from_index(9), None);
    }

    #[test]
    fn the_ejector_fires_only_by_day_with_sky_and_sun() {
        let mut sky = daylight();
        assert!(sky.ejects());
        sky.rain = 1.0;
        assert!(!sky.ejects(), "rain");
        sky.rain = 0.0;
        sky.day_time = 18_000;
        assert!(!sky.ejects(), "night");
        sky.day_time = 100;
        assert!(!sky.ejects(), "the sun is at the horizon");
        sky.day_time = 6_000;
        sky.open_to_sky = false;
        assert!(!sky.ejects(), "a roof");
        assert_eq!(sun_angle(0), 0.0);
        assert_eq!(sun_angle(12_000), 180.0);
    }

    #[test]
    fn the_input_takes_only_component_items() {
        let mut ejector = Ejector::new();
        assert_eq!(ejector.insert_item(Component::Beam, 3), 3);
        assert_eq!(ejector.insert_item(Component::Beam, 100), 61);
        assert_eq!(
            ejector.insert_item(Component::SolarSail, 1),
            0,
            "one item kind per slot"
        );
        assert_eq!(
            ejector.input,
            Some(Input {
                component: Component::Beam,
                count: 64
            })
        );
    }

    #[test]
    fn a_menu_stack_loads_as_one_component_kind_capped() {
        let mut ejector = Ejector::new();
        assert_eq!(ejector.stack(), None);
        ejector.load_stack(Some((Component::Beam, 100)));
        assert_eq!(
            ejector.stack(),
            Some((Component::Beam, INPUT_SLOT_LIMIT)),
            "the slot holds one stack at most"
        );
        ejector.load_stack(Some((Component::SolarSail, 3)));
        assert_eq!(
            ejector.stack(),
            Some((Component::SolarSail, 3)),
            "the menu may swap the kind"
        );
        ejector.load_stack(Some((Component::SolarSail, 0)));
        assert_eq!(ejector.stack(), None, "an empty stack is an empty slot");
        ejector.load_stack(None);
        assert_eq!(ejector.stack(), None);
    }

    #[test]
    fn the_menu_slot_is_the_input_a_shot_consumes() {
        let mut ejector = Ejector::new();
        ejector.load_stack(Some((Component::Beam, 5)));
        ejector.rampup = 1;
        let mut sphere = Sphere::new();
        assert!(matches!(
            fire_once(&mut ejector, &mut sphere),
            Shot::Fired { .. }
        ));
        assert_eq!(
            ejector.stack(),
            Some((Component::Beam, 4)),
            "the shot took one from the slot"
        );
    }

    #[test]
    fn the_menu_data_slots_are_the_bar_and_the_buffer() {
        let mut ejector = Ejector::new();
        ejector.insert_item(Component::Beam, 5);
        ejector.rampup = 2;
        ejector.energy = 10_000;
        assert_eq!(
            ejector.menu_data(),
            [0, 10_000 / MENU_POWER_SCALE],
            "an idle bar and 10,000 FE as kFE"
        );
        let mut sphere = Sphere::new();
        assert_eq!(ejector.tick(daylight(), &mut sphere), Shot::Progressing);
        assert_eq!(ejector.progress, 1);
        assert_eq!(ejector.energy, 10_000 - 2 * 2 * RAIL_EJECTOR_CONSUME);
        assert_eq!(
            ejector.menu_data(),
            [1, (10_000 - 160) / MENU_POWER_SCALE],
            "the bar's progress and the buffer after the tick's cost"
        );
        ejector.energy = RAIL_EJECTOR_POWER_BUFFER;
        assert_eq!(
            ejector.menu_data()[1],
            RAIL_EJECTOR_POWER_BUFFER / MENU_POWER_SCALE
        );
        assert!(
            ejector.menu_data()[1] <= i32::from(i16::MAX),
            "a data slot is 16-bit on the wire, so the buffer must not be sent raw"
        );
    }

    #[test]
    fn the_first_bar_cycle_fires_nothing_because_the_rampup_starts_at_zero() {
        let mut ejector = Ejector::new();
        ejector.insert_item(Component::Beam, 5);
        let mut sphere = Sphere::new();
        let mut last = Shot::Progressing;
        for _ in 0..EJECTOR_PROGRESS_TICKS {
            last = ejector.tick(daylight(), &mut sphere);
        }
        assert_eq!(last, Shot::Fired { beams: 0, sails: 0 });
        assert_eq!(sphere.beams, 0);
        assert_eq!(ejector.input.as_ref().map(|input| input.count), Some(5));
        assert_eq!(ejector.rampup, 1);
        // 30 is set on the firing tick and the same tick's tail takes one.
        assert_eq!(ejector.cooldown, EJECTOR_COOLDOWN_TICKS - 1);
    }

    #[test]
    fn the_next_cycles_fire_one_then_two_items() {
        let mut ejector = Ejector::new();
        ejector.insert_item(Component::Beam, 5);
        ejector.rampup = 1; // as the first cycle leaves it
        ejector.energy = RAIL_EJECTOR_POWER_BUFFER;
        let mut sphere = Sphere::new();
        assert_eq!(
            fire_once(&mut ejector, &mut sphere),
            Shot::Fired { beams: 1, sails: 0 }
        );
        assert_eq!(ejector.rampup, 2);
        assert_eq!(
            fire_once(&mut ejector, &mut sphere),
            Shot::Fired { beams: 2, sails: 0 }
        );
        assert_eq!(ejector.rampup, 3);
        // The third shot wants three but only two are left: it fires two and the
        // ramp-up falls back to one.
        assert_eq!(
            fire_once(&mut ejector, &mut sphere),
            Shot::Fired { beams: 2, sails: 0 }
        );
        assert_eq!(ejector.rampup, 1);
        assert_eq!(ejector.input, None);
        assert_eq!(sphere.beams, 5);
        // 120 ticks each at ramp-up 1, 2 and 3, at 40 FE a step.
        assert_eq!(
            ejector.energy,
            RAIL_EJECTOR_POWER_BUFFER
                - 120 * RAIL_EJECTOR_CONSUME
                - 120 * 4 * RAIL_EJECTOR_CONSUME
                - 120 * 9 * RAIL_EJECTOR_CONSUME
        );
    }

    #[test]
    fn without_power_the_rampup_never_grows_past_one() {
        let mut ejector = Ejector::new();
        ejector.insert_item(Component::Beam, 5);
        ejector.rampup = 1;
        let mut sphere = Sphere::new();
        assert_eq!(
            fire_once(&mut ejector, &mut sphere),
            Shot::Fired { beams: 1, sails: 0 }
        );
        // The next cycle cannot pay 2² × 40, so it fires one item again.
        assert_eq!(
            fire_once(&mut ejector, &mut sphere),
            Shot::Fired { beams: 1, sails: 0 }
        );
        // Once the cooldown is over, the unpayable ramp-up falls back.
        for _ in 0..(EJECTOR_COOLDOWN_TICKS + 2) {
            ejector.tick(daylight(), &mut sphere);
        }
        assert_eq!(ejector.rampup, 1);
    }

    #[test]
    fn a_sail_grows_the_sphere_only_when_a_beam_supports_it() {
        let mut ejector = Ejector::new();
        ejector.insert_item(Component::SolarSailPackage, 1);
        ejector.rampup = 1;
        let mut sphere = Sphere::new();
        assert!(!ejector.can_progress(daylight(), &sphere));
        sphere.beams = 2; // supports twelve sails
        assert_eq!(
            fire_once(&mut ejector, &mut sphere),
            Shot::Fired { beams: 0, sails: 8 }
        );
        assert_eq!(sphere.solar_panels, 8);
    }

    #[test]
    fn a_rampup_that_cannot_pay_falls_back_to_one_item() {
        let mut ejector = Ejector::new();
        ejector.insert_item(Component::Beam, 5);
        ejector.rampup = 2;
        ejector.energy = 100; // under 2² × 40
        let mut sphere = Sphere::new();
        assert_eq!(ejector.tick(daylight(), &mut sphere), Shot::Idle);
        assert_eq!(ejector.rampup, 1);
        assert_eq!(ejector.progress, 0);
        ejector.energy = 160;
        assert_eq!(ejector.tick(daylight(), &mut sphere), Shot::Progressing);
        assert_eq!(ejector.energy, 120);
    }

    #[test]
    fn the_ejector_buffer_clamps_to_four_hundred_thousand() {
        let mut ejector = Ejector::new();
        assert_eq!(ejector.insert_energy(500_000), RAIL_EJECTOR_POWER_BUFFER);
        assert_eq!(ejector.energy(), RAIL_EJECTOR_POWER_BUFFER);
        assert_eq!(ejector.insert_energy(10), 0);
        ejector.energy = -50;
        assert_eq!(ejector.energy(), 0);
    }

    // --- the sphere-percentage advancements ---------------------------------

    #[test]
    fn the_milestones_are_the_jars_six() {
        assert_eq!(MILESTONES, [5, 15, 25, 50, 75, 100]);
    }

    #[test]
    fn a_sphere_reaches_each_milestone_at_its_percentage() {
        assert_eq!(milestones_reached(0.0), Vec::<i32>::new());
        assert_eq!(milestones_reached(4.999), Vec::<i32>::new());
        assert_eq!(milestones_reached(5.0), vec![5]);
        assert_eq!(milestones_reached(14.999), vec![5]);
        assert_eq!(milestones_reached(15.0), vec![5, 15]);
        assert_eq!(milestones_reached(99.9), vec![5, 15, 25, 50, 75]);
        assert_eq!(milestones_reached(100.0), MILESTONES.to_vec());
        assert_eq!(
            milestones_reached(250.0),
            MILESTONES.to_vec(),
            "a value past 100% still grants every milestone once"
        );
    }

    #[test]
    fn each_milestone_names_its_own_trigger() {
        assert_eq!(milestone_trigger(5), "dysoncubeproject:sphere_percentage_5");
        assert_eq!(
            milestone_trigger(100),
            "dysoncubeproject:sphere_percentage_100"
        );
        let unique: std::collections::BTreeSet<String> =
            MILESTONES.into_iter().map(milestone_trigger).collect();
        assert_eq!(unique.len(), MILESTONES.len(), "one trigger per milestone");
    }

    #[test]
    fn publishing_happens_every_two_hundred_ticks() {
        for time in [0, 200, 400, 1_000] {
            assert!(publishes_at(time), "t={time} publishes");
        }
        for time in [1, 199, 201, 399, 1_001] {
            assert!(!publishes_at(time), "t={time} does not publish");
        }
        assert!(publishes_at(-200), "a negative clock wraps");
        assert!(!publishes_at(-199));
    }
}
