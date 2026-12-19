// Game-side glue for the Dyson Cube Project ray receiver and its shared sphere
// (slices 1–2).
//
// The rules live in [`crate::runtime`]; this module only reads the world, calls the
// runtime and writes the result back.
//
// Shape, as upstream has it: placing the controller reserves a 3×6×3 box of air
// (`MultiblockStructure.validateSpace`), the placement writes sixteen
// `multiblock_structure` placeholders around it, and a broken placeholder takes
// the controller with it. The spheres are the **level's** shared store, one
// `SPHERES` attachment saved with the dimension (`DysonSphereProgressSavedData`):
// `spheres` by id and `subscribedPlayers` by UUID, a player's own UUID when they
// subscribed to none. A controller subscribes on placement and saves its sphere id;
// the level tick generates power for every sphere once, and each server tick a
// receiver pulls what its buffer has room for when the sky allows
// (`Level.isDay && !isRaining && canSeeSky`) and hands up to 50,000,000 FE to the
// block below.
//
// Read from Dyson Cube Project 1.0.5 (`MultiblockStructure.validateSpace`,
// `RayReceiverControllerBlock.setPlacedBy/onRemove`, `MultiblockStructureBlock`,
// `RayReceiverBlockEntity.serverTick`, `DysonSphereStructure`,
// `DysonSphereProgressSavedData`, `Config`, `DysonCubeProject`'s level tick and
// commands). See `../FINDINGS.md`.
use std::sync::Arc;

use mod_api::{
    AttachmentCodec, AttachmentError, AttachmentType, BlockShapeKind, BlockUpdateFlags,
    CommandArgument, CommandArgumentValue, CommandSource, Compound, DimensionKey, Direction,
    ENERGY, Holder, Host, HostTransaction, Identifier, InteractionResult, ItemStack, LevelHost,
    LevelRef, ModBlockEntityView, ModContainer, ModEnergyBuffer, Screen, ServerHost, Tag, Text,
};

use mod_api::{CriterionContext, CriterionTest, CriterionTestError};

use crate::runtime::{
    Buffer, Component, EJECTOR_MAX_RAMPUP, EJECTOR_PROGRESS_TICKS, Ejector, Input, Machine,
    RAIL_EJECTOR_POWER_BUFFER, RAY_RECEIVER_EXTRACT_POWER, RAY_RECEIVER_POWER_BUFFER, Shot, Sky,
    Sphere, SphereOp, Spheres, Stat, USAGE, harvest, is_air, open_to_sky_of, uuid_text,
    validate_space_of, volume,
};

use crate::runtime::{milestone_trigger, milestones_reached, publishes_at};

pub(crate) const CONTROLLER: &str = "dysoncubeproject:ray_receiver_controller";
pub(crate) const EJECTOR: &str = "dysoncubeproject:em_railejector_controller";
pub(crate) const STRUCTURE: &str = "dysoncubeproject:multiblock_structure";
const AIR: &str = "minecraft:air";
/// The only level whose tick generates sphere power (`DysonCubeProject`'s
/// `LevelTickEvent.Pre` guard).
const OVERWORLD: DimensionKey = DimensionKey::OVERWORLD;
/// The sixteen placeholders the ray receiver writes.
const PLACEHOLDERS: usize = 16;
/// The ten placeholders the EM Rail Ejector writes.
const EJECTOR_PLACEHOLDERS: usize = 10;
/// The receiver's saved sphere id (`RayReceiverBlockEntity`'s `@Save dysonSphereId`),
/// read by the ejector too.
const SPHERE_ID: &str = "dysonSphereId";
/// The ejector's input slot, kept in its saved compound: one item id and a count
/// (upstream's `InventoryComponent("input", …, 1)` as plain saved data).
const EJECTOR_INPUT: &str = "Input";
const EJECTOR_INPUT_COUNT: &str = "InputCount";
/// The menu type the ejector's container opens, declared by
/// `data/dysoncubeproject/horizon/menu/em_railejector_controller.json`.
pub(crate) const EJECTOR_MENU: &str = "dysoncubeproject:em_railejector_controller";
/// The ejector's progress bar, ramp-up and cooldown, saved beside the buffer.
const EJECTOR_PROGRESS: &str = "progress";
const EJECTOR_RAMPUP: &str = "rampup";
const EJECTOR_COOLDOWN: &str = "cooldown";

/// The level's spheres: `DysonSphereProgressSavedData` as one level attachment
/// (`Holder::Level`), which the game saves into the dimension's
/// `data/horizon/attachments.dat`. The codec is upstream's `save`/`load` shape.
static SPHERES: AttachmentType<Spheres> = AttachmentType {
    namespace: "dysoncubeproject",
    name: "spheres",
    default: Spheres::new,
    codec: Some(AttachmentCodec {
        encode: encode_spheres,
        decode: decode_spheres,
    }),
    copy_on_death: false,
    sync: false,
};

/// Upstream's five usages plus our operator energy form, all at permission level 4,
/// and the two GUI messages as player commands (level 0: anyone may join a sphere).
pub(crate) const USAGES: [(&str, u8); 8] = [
    ("dysoncubeproject status <pos:block_pos>", 4),
    (
        "dysoncubeproject set beams <sphere:word> <value:integer>",
        4,
    ),
    (
        "dysoncubeproject set panels <sphere:word> <value:integer>",
        4,
    ),
    (
        "dysoncubeproject add beams <sphere:word> <delta:integer>",
        4,
    ),
    (
        "dysoncubeproject add panels <sphere:word> <delta:integer>",
        4,
    ),
    ("dysoncubeproject energy <pos:block_pos> <value:integer>", 4),
    ("dysoncubeproject subscribe <sphere:word>", 0),
    ("dysoncubeproject unsubscribe", 0),
];

/// `Level.setBlock`'s `UPDATE_ALL`: neighbours and clients are told.
fn update_all() -> BlockUpdateFlags {
    BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS
}

fn read_int(nbt: &Compound, key: &str) -> i32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

fn write_int(nbt: &mut Compound, key: &str, value: i32) {
    nbt.insert(key.into(), Tag::Int(value));
}

fn read_string(nbt: &Compound, key: &str) -> String {
    match nbt.get(&key.into()) {
        Some(Tag::String(value)) => value.to_string_lossy(),
        _ => String::new(),
    }
}

fn write_string(nbt: &mut Compound, key: &str, value: &str) {
    nbt.insert(key.into(), Tag::String(value.into()));
}

/// One sphere as `DysonSphereStructure.serializeNBT` saves it.
fn sphere_of(nbt: &Compound) -> Sphere {
    let mut sphere = Sphere::new();
    sphere.beams = read_int(nbt, "beams").max(0);
    sphere.solar_panels = read_int(nbt, "solarPanels").max(0);
    sphere.stored_power = read_int(nbt, "storedPower").max(0);
    sphere.last_consumed_power = read_int(nbt, "lastConsumedPower").max(0);
    sphere
}

/// `DysonSphereProgressSavedData.save`: `spheres` and `subscribedPlayers`.
fn encode_spheres(spheres: &Spheres) -> Result<Compound, AttachmentError> {
    let mut list = Compound::new();
    for (id, sphere) in &spheres.spheres {
        let mut one = Compound::new();
        write_int(&mut one, "beams", sphere.beams);
        write_int(&mut one, "solarPanels", sphere.solar_panels);
        write_int(&mut one, "storedPower", sphere.stored_power);
        write_int(&mut one, "lastConsumedPower", sphere.last_consumed_power);
        list.insert(id.as_str().into(), Tag::Compound(one));
    }
    let mut subscribers = Compound::new();
    for (player, id) in &spheres.subscribed {
        subscribers.insert(player.as_str().into(), Tag::String(id.as_str().into()));
    }
    let mut saved = Compound::new();
    saved.insert("spheres".into(), Tag::Compound(list));
    saved.insert("subscribedPlayers".into(), Tag::Compound(subscribers));
    Ok(saved)
}

/// `DysonSphereProgressSavedData.load`: what `encode_spheres` wrote. A value of the
/// wrong shape is skipped, as a saved data that starts over does.
fn decode_spheres(saved: &Compound) -> Result<Spheres, AttachmentError> {
    let mut spheres = Spheres::new();
    if let Some(Tag::Compound(list)) = saved.get(&"spheres".into()) {
        for (id, value) in list {
            let Tag::Compound(one) = value else {
                continue;
            };
            spheres.spheres.insert(id.to_string_lossy(), sphere_of(one));
        }
    }
    if let Some(Tag::Compound(subscribers)) = saved.get(&"subscribedPlayers".into()) {
        for (player, value) in subscribers {
            let Tag::String(id) = value else {
                continue;
            };
            spheres
                .subscribed
                .insert(player.to_string_lossy(), id.to_string_lossy());
        }
    }
    Ok(spheres)
}

/// The level's spheres (`Holder::Level` is the level in place), empty when none were
/// ever stored: a read never writes the store.
pub(crate) fn spheres_of(host: &mut dyn ServerHost) -> Spheres {
    SPHERES
        .get_existing(host.attachments(), Holder::Level)
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// Replaces the level's spheres after a change.
pub(crate) fn store_spheres(host: &mut dyn ServerHost, spheres: Spheres) {
    let _ = SPHERES.set(host.attachments(), Holder::Level, spheres);
}

/// `DysonCubeProject`'s level tick: every sphere of the level refills its reservoir
/// once, so two receivers on one sphere share that tick's power instead of each
/// generating it.
pub(crate) fn generate_spheres(host: &mut dyn ServerHost) {
    let mut spheres = spheres_of(host);
    if spheres.spheres.is_empty() {
        return;
    }
    spheres.generate();
    store_spheres(host, spheres);
}

/// `RayReceiverControllerBlock.setPlacedBy`'s subscription: the placer's sphere
/// (`getSubscribedFor`), created when absent, is saved in the controller as its
/// `dysonSphereId`.
pub(crate) fn subscribe_receiver(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    placer: u128,
) -> Option<String> {
    let player = uuid_text(placer);
    let mut spheres = spheres_of(host);
    let id = spheres.sphere_for(&player);
    spheres.subscribe(&player, &id);
    store_spheres(host, spheres);
    let mut patch = Compound::new();
    write_string(&mut patch, SPHERE_ID, &id);
    if let Some(entity) = host.block_entity(level, pos) {
        let _ = entity.merge_data(host, patch);
    }
    Some(id)
}

/// The controller a placeholder belongs to (`MultiblockStructureBlockEntity`'s
/// saved `controllerPos`).
pub(crate) fn controller_of(nbt: &Compound) -> [i32; 3] {
    [
        read_int(nbt, "controllerX"),
        read_int(nbt, "controllerY"),
        read_int(nbt, "controllerZ"),
    ]
}

pub(crate) fn store_controller(nbt: &mut Compound, controller: [i32; 3]) {
    write_int(nbt, "controllerX", controller[0]);
    write_int(nbt, "controllerY", controller[1]);
    write_int(nbt, "controllerZ", controller[2]);
}

/// The receiver's declared FE buffer: a 100,000,000 FE store that takes nothing
/// and gives 50,000,000 a call, reachable from below only — upstream registers
/// `Capabilities.EnergyStorage.BLOCK` on `Direction.DOWN`.
pub(crate) fn energy_buffer() -> ModEnergyBuffer {
    ModEnergyBuffer {
        capacity: RAY_RECEIVER_POWER_BUFFER,
        max_insert: 0,
        max_extract: RAY_RECEIVER_EXTRACT_POWER,
        insert_faces: [false; 6],
        // `Direction::ALL` is Down, Up, North, South, West, East.
        extract_faces: [true, false, false, false, false, false],
    }
}

/// The level the server is ticking. A block-entity tick is not told its level
/// (`BlockEntityTickEvent` carries only the position), so the level in place is
/// the one that is ticking.
pub(crate) fn level_in_place(host: &dyn ServerHost) -> Option<LevelRef> {
    host.levels()
        .list_levels()
        .into_iter()
        .find(|level| level.in_place(host))
}

/// The block's registry id at `pos`, or none where the chunk is not loaded.
fn block_id(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
    let state = level.block_state(host, pos)?;
    host.block_state_string(state)
}

fn is_block(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3], id: &str) -> bool {
    block_id(host, level, pos).as_deref() == Some(id)
}

/// `MultiblockStructure.validateSpace` over the live level host: every cell of
/// the machine's box must be air, the controller's own cell included. A cell that
/// cannot be read is refused rather than assumed clear.
pub(crate) fn placement_allowed(level: &dyn LevelHost, machine: Machine, anchor: [i32; 3]) -> bool {
    validate_space_of(
        machine,
        |pos| {
            level
                .block_state(pos)
                .and_then(|state| level.state_block(state))
                .is_some_and(is_air)
        },
        anchor,
    )
    .is_ok()
}

/// `setPlacedBy`: the placeholders around a fresh controller, each pointing back
/// at it. Answers how many were written.
pub(crate) fn form_shell(
    host: &mut dyn ServerHost,
    level: LevelRef,
    machine: Machine,
    anchor: [i32; 3],
) -> usize {
    let Some(structure) = host
        .block_key(STRUCTURE)
        .and_then(|key| host.block_state_default(key))
    else {
        return 0;
    };
    let mut written = 0;
    for at in machine.shell(anchor) {
        if !level
            .set_block(host, at, structure, update_all())
            .unwrap_or(false)
        {
            continue;
        }
        if let Some(entity) = host.block_entity(level, at) {
            let mut data = Compound::new();
            store_controller(&mut data, anchor);
            let _ = entity.merge_data(host, data);
        }
        written += 1;
    }
    written
}

/// The controller this placeholder belongs to, if the block there is one of ours.
fn shell_controller(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<[i32; 3]> {
    if !is_block(host, level, pos, STRUCTURE) {
        return None;
    }
    let entity = host.block_entity(level, pos)?;
    let data = entity.data(host)?;
    Some(controller_of(&data))
}

/// How many of the machine's placeholders this controller still owns.
pub(crate) fn placeholder_count(
    host: &dyn ServerHost,
    level: LevelRef,
    machine: Machine,
    controller: [i32; 3],
) -> usize {
    machine
        .shell(controller)
        .iter()
        .filter(|at| shell_controller(host, level, **at) == Some(controller))
        .count()
}

/// Sets this controller's placeholders back to air, except `keep` (the cell the
/// game is removing itself). Answers how many were cleared.
pub(crate) fn clear_shell(
    host: &mut dyn ServerHost,
    level: LevelRef,
    machine: Machine,
    controller: [i32; 3],
    keep: Option<[i32; 3]>,
) -> usize {
    let Some(air) = host.block_state_id(AIR) else {
        return 0;
    };
    let mut cleared = 0;
    for at in machine.shell(controller) {
        if Some(at) == keep || shell_controller(host, level, at) != Some(controller) {
            continue;
        }
        if level
            .set_block(host, at, air, update_all())
            .unwrap_or(false)
        {
            cleared += 1;
        }
    }
    cleared
}

/// Which machine a controller position holds, if it is one of ours.
fn machine_at(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<Machine> {
    if is_block(host, level, pos, CONTROLLER) {
        Some(Machine::Receiver)
    } else if is_block(host, level, pos, EJECTOR) {
        Some(Machine::Ejector)
    } else {
        None
    }
}

/// A broken placeholder drops its controller, as `MultiblockStructureBlock.
/// `onRemove` calls `world.destroyBlock(controllerPos, true)`.
pub(crate) fn break_placeholder(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(controller) = shell_controller(host, level, pos) else {
        return;
    };
    let Some(machine) = machine_at(host, level, controller) else {
        return;
    };
    clear_shell(host, level, machine, controller, Some(pos));
    let _ = level.destroy_block(host, controller, true, None, false);
}

/// A broken controller clears its placeholders (`onRemove`).
pub(crate) fn break_controller(
    host: &mut dyn ServerHost,
    level: LevelRef,
    machine: Machine,
    pos: [i32; 3],
) {
    clear_shell(host, level, machine, pos, None);
}

/// Vanilla's `MOTION_BLOCKING` for one cell: a collision box, or a fluid.
fn blocks_motion(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
    if level
        .fluid_state(host, pos)
        .is_some_and(|fluid| !fluid.is_empty())
    {
        return true;
    }
    let Some(state) = level.block_state(host, pos) else {
        return false;
    };
    level
        .block_shape(host, state, pos, BlockShapeKind::Collision)
        .is_some_and(|boxes| !boxes.is_empty())
}

/// The world facts `Level.isDay/isRaining/canSeeSky` read, for either machine.
pub(crate) fn sky_at(
    host: &dyn ServerHost,
    level: LevelRef,
    machine: Machine,
    pos: [i32; 3],
) -> Sky {
    let (lowest, height) = level.height(host).unwrap_or((0, 0));
    Sky {
        overworld: level.dimension() == OVERWORLD,
        day_time: level.day_time(host).unwrap_or(0),
        rain: level.weather(host).map_or(0.0, |(rain, _)| rain),
        open_to_sky: open_to_sky_of(
            machine,
            |at| blocks_motion(host, level, at),
            pos,
            lowest + height,
        ),
    }
}

/// One server tick of the controller (`RayReceiverBlockEntity.serverTick`): pull from
/// the level's shared sphere the controller subscribed to, then give what the buffer
/// offers to the block below, whose energy capability is asked through its up face as
/// vanilla's `getCapability(…, pos.below(), Direction.UP)` does.
pub(crate) fn receiver_tick(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    nbt: &mut Compound,
) {
    let sky = sky_at(host, level, Machine::Receiver, pos);
    let mut buffer = Buffer::new(read_int(nbt, "energy"));
    let id = read_string(nbt, SPHERE_ID);
    if !id.is_empty() {
        let mut spheres = spheres_of(host);
        let took = harvest(&mut buffer, spheres.sphere_mut(&id), sky);
        if took > 0 {
            store_spheres(host, spheres);
        }
    }
    let offer = buffer.offer_down();
    let mut down = 0;
    if offer > 0 {
        let below = [pos[0], pos[1] - 1, pos[2]];
        // The block below's energy handler through its up face, as vanilla's
        // `getCapability(…, pos.below(), Direction.UP)` asks it.
        if let Some(handler) = level.capability(host, &ENERGY, below, Some(Direction::Up)) {
            let amount = u32::try_from(offer).unwrap_or(u32::MAX);
            // One transactional insert: it answers what went in, which is what the
            // buffer gives up (0.1.0 simulated and then committed, two calls). The
            // transaction cannot fail, so its `Infallible` error never exists.
            let accepted = host
                .transaction(|host, tx| {
                    Ok::<u32, core::convert::Infallible>(handler.insert(host, tx, amount))
                })
                .unwrap_or_else(|never| match never {});
            down = buffer.take_down(i32::try_from(accepted).unwrap_or(i32::MAX));
        }
    }
    write_int(nbt, "energy", buffer.energy);
    write_int(nbt, "down", down);
}

/// The controller's readout: the six lines of upstream's `DysonProgressGuiAddon`
/// (`Dyson Information`, `Progress`, `Power Gen`, `Power Con`, `Beams`, `Sails`)
/// plus the sphere it reads and the buffer the GUI's energy bar draws.
pub(crate) fn status_text(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> String {
    if is_block(host, level, pos, CONTROLLER) {
        return receiver_status(host, level, pos);
    }
    if is_block(host, level, pos, EJECTOR) {
        return ejector_status(host, level, pos);
    }
    format!("No controller at {}, {}, {}.", pos[0], pos[1], pos[2])
}

fn receiver_status(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> String {
    let shared: &dyn ServerHost = host;
    let Some(data) = host
        .block_entity(level, pos)
        .and_then(|entity| entity.data(shared))
    else {
        return format!("No controller at {}, {}, {}.", pos[0], pos[1], pos[2]);
    };
    let id = read_string(&data, SPHERE_ID);
    let sphere = if id.is_empty() {
        None
    } else {
        spheres_of(host).sphere(&id).copied()
    };
    let sphere = sphere.unwrap_or_default();
    let named = if id.is_empty() { "none" } else { &id };
    let placeholders = placeholder_count(host, level, Machine::Receiver, pos);
    let box_size = volume(pos).size();
    let formed = if placeholders == PLACEHOLDERS {
        "formed"
    } else {
        "not formed"
    };
    format!(
        "Ray Receiver at {},{},{}: {formed}, box {}x{}x{}, structure {placeholders}/{PLACEHOLDERS}, sphere '{named}', beams {}, sails {}/{}, progress {}%, gen {} FE/t, con {} FE/t, stored {}, buffer {}/{} FE, down {}, t={}",
        pos[0],
        pos[1],
        pos[2],
        box_size[0],
        box_size[1],
        box_size[2],
        sphere.beams,
        sphere.solar_panels,
        sphere.max_solar_panels(),
        (sphere.progress() * 100.0).round() as i64,
        sphere.generation_per_tick(),
        sphere.last_consumed_power,
        sphere.stored_power,
        read_int(&data, "energy").max(0),
        RAY_RECEIVER_POWER_BUFFER,
        read_int(&data, "down").max(0),
        level.game_time(host).unwrap_or(0)
    )
}

/// The ejector's readout: the same sphere lines the receiver prints (upstream's
/// GUI addon is shared), plus its bar, its ramp-up, its slot and its buffer.
fn ejector_status(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> String {
    let Some(entity) = host.block_entity(level, pos) else {
        return format!("No controller at {}, {}, {}.", pos[0], pos[1], pos[2]);
    };
    let Some(data) = entity.data(&*host) else {
        return format!("No controller at {}, {}, {}.", pos[0], pos[1], pos[2]);
    };
    let input = match entity.item_slot(&*host, 0) {
        Ok(Some(stack)) => match component_of(&*host, stack.item()) {
            Some(component) => format!("{} x{}", component.id(), stack.count()),
            None => format!("unknown x{}", stack.count()),
        },
        _ => "empty".to_owned(),
    };
    let id = read_string(&data, SPHERE_ID);
    let sphere = if id.is_empty() {
        None
    } else {
        spheres_of(host).sphere(&id).copied()
    };
    let sphere = sphere.unwrap_or_default();
    let ejector = ejector_of(&data);
    let menu_data = entity
        .data_slots(&*host)
        .map_or_else(|| "none".to_owned(), |slots| format!("{slots:?}"));
    let named = if id.is_empty() { "none" } else { &id };
    let placeholders = placeholder_count(host, level, Machine::Ejector, pos);
    let formed = if placeholders == EJECTOR_PLACEHOLDERS {
        "formed"
    } else {
        "not formed"
    };
    format!(
        "EM Rail Ejector at {},{},{}: {formed}, box 3x3x3, structure {placeholders}/{EJECTOR_PLACEHOLDERS}, sphere '{named}', beams {}, sails {}/{}, progress {}%, input {input}, bar {}/{}, rampup {}, power {}/{} FE, data {menu_data}, t={}",
        pos[0],
        pos[1],
        pos[2],
        sphere.beams,
        sphere.solar_panels,
        sphere.max_solar_panels(),
        (sphere.progress() * 100.0).round() as i64,
        ejector.progress,
        EJECTOR_PROGRESS_TICKS,
        ejector.rampup,
        ejector.energy(),
        RAIL_EJECTOR_POWER_BUFFER,
        level.game_time(host).unwrap_or(0)
    )
}

/// Our operator form: writes `value` (clamped to the machine's capacity) into the
/// controller's FE buffer at `pos`, and answers what the buffer now holds. It is
/// the in-game FE source the pin's own content does not provide; upstream has no
/// equivalent (its machines are filled by other mods' energy).
pub(crate) fn top_up(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    value: i32,
) -> String {
    let Some(machine) = machine_at(host, level, pos) else {
        return format!("No controller at {}, {}, {}.", pos[0], pos[1], pos[2]);
    };
    let Some(entity) = host.block_entity(level, pos) else {
        return format!("No controller at {}, {}, {}.", pos[0], pos[1], pos[2]);
    };
    let capacity = machine.energy_capacity();
    let stored = machine.clamp_energy(value);
    let mut patch = Compound::new();
    write_int(&mut patch, "energy", stored);
    let _ = entity.merge_data(host, patch);
    let name = match machine {
        Machine::Receiver => "Ray Receiver",
        Machine::Ejector => "EM Rail Ejector",
    };
    let clamped = if stored == value {
        String::new()
    } else {
        format!(" (clamped from {value})")
    };
    format!(
        "Set energy of {name} at {},{},{} to {stored}/{capacity} FE{clamped}",
        pos[0], pos[1], pos[2]
    )
}

/// Upstream's `set`/`add` on one sphere of the level, by its id, with upstream's
/// messages.
pub(crate) fn change_sphere(
    host: &mut dyn ServerHost,
    id: &str,
    stat: Stat,
    value: i32,
    add: bool,
) -> String {
    let mut spheres = spheres_of(host);
    let now = match (stat, add) {
        (Stat::Beams, false) => spheres.set_beams(id, value),
        (Stat::Beams, true) => spheres.add_beams(id, value),
        (Stat::Panels, false) => spheres.set_panels(id, value),
        (Stat::Panels, true) => spheres.add_panels(id, value),
    };
    store_spheres(host, spheres);
    let name = match stat {
        Stat::Beams => "beams",
        Stat::Panels => "solar panels",
    };
    if add {
        format!("{name} for sphere '{id}' is now {now}")
    } else {
        format!("Set {name} for sphere '{id}' to {now}")
    }
}

/// One `/dysoncubeproject` line, after the dispatcher resolved its typed
/// arguments (0.1.0 split the raw words itself; the SDK hands over the parsed
/// form, so no string is re-parsed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Invocation {
    /// One of upstream's forms.
    Sphere(SphereOp),
    /// Our operator form: fill the controller's FE buffer at a position.
    Energy { pos: [i32; 3], value: i32 },
    /// The subscribe button's message: this player reads that sphere.
    Subscribe { sphere: String },
    /// The unsubscribe button's message: back to the player's own sphere.
    Unsubscribe,
    /// Ours, but not one of its forms.
    Usage,
    /// Another command: the mod leaves it alone.
    NotOurs,
}

pub(crate) fn invocation(literals: &[String], arguments: &[CommandArgument]) -> Invocation {
    let words = literals.iter().map(String::as_str).collect::<Vec<_>>();
    let ["dysoncubeproject", rest @ ..] = words.as_slice() else {
        return Invocation::NotOurs;
    };
    let position = || match argument(arguments, "pos") {
        Some(CommandArgumentValue::BlockPos(pos)) => Some(*pos),
        _ => None,
    };
    let sphere = || match argument(arguments, "sphere") {
        Some(CommandArgumentValue::String(id)) if !id.is_empty() => Some(id.clone()),
        _ => None,
    };
    match *rest {
        ["status"] => match position() {
            Some(pos) => Invocation::Sphere(SphereOp::Status { pos }),
            None => Invocation::Usage,
        },
        [change @ ("set" | "add"), stat] => {
            let Some(stat) = stat_of(stat) else {
                return Invocation::Usage;
            };
            let (Some(sphere), Some(CommandArgumentValue::Integer(value))) = (
                sphere(),
                argument(arguments, "value").or_else(|| argument(arguments, "delta")),
            ) else {
                return Invocation::Usage;
            };
            Invocation::Sphere(if change == "set" {
                SphereOp::Set {
                    stat,
                    sphere,
                    value: *value,
                }
            } else {
                SphereOp::Add {
                    stat,
                    sphere,
                    value: *value,
                }
            })
        }
        ["energy"] => {
            let (Some(pos), Some(CommandArgumentValue::Integer(value))) =
                (position(), argument(arguments, "value"))
            else {
                return Invocation::Usage;
            };
            Invocation::Energy { pos, value: *value }
        }
        ["subscribe"] => match sphere() {
            Some(sphere) => Invocation::Subscribe { sphere },
            None => Invocation::Usage,
        },
        ["unsubscribe"] => Invocation::Unsubscribe,
        _ => Invocation::Usage,
    }
}

fn stat_of(word: &str) -> Option<Stat> {
    match word {
        "beams" => Some(Stat::Beams),
        "panels" => Some(Stat::Panels),
        _ => None,
    }
}

/// The last argument registered under `name`.
fn argument<'a>(arguments: &'a [CommandArgument], name: &str) -> Option<&'a CommandArgumentValue> {
    arguments
        .iter()
        .rev()
        .find(|entry| entry.name == name)
        .map(|entry| &entry.value)
}

/// Answers one `/dysoncubeproject` line: `true` when it was ours.
pub(crate) fn run_command(
    host: &mut dyn ServerHost,
    level: LevelRef,
    source: &CommandSource,
    literals: &[String],
    arguments: &[CommandArgument],
) -> bool {
    let message = match invocation(literals, arguments) {
        Invocation::NotOurs => return false,
        Invocation::Usage => USAGE.to_owned(),
        Invocation::Energy { pos, value } | Invocation::Sphere(SphereOp::Energy { pos, value }) => {
            top_up(host, level, pos, value)
        }
        Invocation::Sphere(SphereOp::Status { pos }) => status_text(host, level, pos),
        Invocation::Sphere(SphereOp::Set {
            stat,
            sphere,
            value,
        }) => change_sphere(host, &sphere, stat, value, false),
        Invocation::Sphere(SphereOp::Add {
            stat,
            sphere,
            value,
        }) => change_sphere(host, &sphere, stat, value, true),
        Invocation::Subscribe { sphere } | Invocation::Sphere(SphereOp::Subscribe { sphere }) => {
            subscribe_player(host, source, &sphere)
        }
        Invocation::Unsubscribe | Invocation::Sphere(SphereOp::Unsubscribe) => {
            unsubscribe_player(host, source)
        }
    };
    // Routed to the command's source, as vanilla's own feedback is.
    let _ = host.commands().feedback(Text::literal(message));
    true
}

/// The player a command runs as, when its source is one.
fn player_of(source: &CommandSource) -> Option<String> {
    match source {
        CommandSource::Player { player, .. } => Some(uuid_text(player.uuid())),
        _ => None,
    }
}

/// `ClientSubscribeSphereMessage` with a sphere id: the caller reads that sphere
/// from now on. A subscription maps the player only; the sphere itself appears when
/// a controller is placed by them (`computeIfAbsent` in `setPlacedBy`).
pub(crate) fn subscribe_player(
    host: &mut dyn ServerHost,
    source: &CommandSource,
    sphere: &str,
) -> String {
    let Some(player) = player_of(source) else {
        return "Only a player can subscribe to a sphere.".to_owned();
    };
    let mut spheres = spheres_of(host);
    spheres.set_subscribed(&player, sphere);
    store_spheres(host, spheres);
    format!("Subscribed to sphere '{sphere}'.")
}

/// `ClientSubscribeSphereMessage` with `"-"`: the caller is back on their own UUID.
pub(crate) fn unsubscribe_player(host: &mut dyn ServerHost, source: &CommandSource) -> String {
    let Some(player) = player_of(source) else {
        return "Only a player can subscribe to a sphere.".to_owned();
    };
    let mut spheres = spheres_of(host);
    spheres.unsubscribe(&player);
    store_spheres(host, spheres);
    format!("Unsubscribed; your own sphere is '{player}'.")
}

// --- the EM Rail Ejector (slice 3) -------------------------------------------------------

/// Which machine a controller position holds, if it is one of ours.
pub(crate) fn machine_placed(
    host: &dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<Machine> {
    machine_at(host, level, pos)
}

/// `EMRailEjectorBlockEntity`'s saved counters and buffer, read from its compound.
/// The input is not here: it is the container's one item slot (`Items`), which the
/// menu opens on.
pub(crate) fn ejector_of(nbt: &Compound) -> Ejector {
    Ejector {
        energy: read_int(nbt, "energy").max(0),
        input: None,
        progress: read_int(nbt, EJECTOR_PROGRESS).clamp(0, EJECTOR_PROGRESS_TICKS),
        rampup: read_int(nbt, EJECTOR_RAMPUP).clamp(0, EJECTOR_MAX_RAMPUP),
        cooldown: read_int(nbt, EJECTOR_COOLDOWN).max(0),
    }
}

/// The input 0.2.5 saved in the ejector's compound, before its menu slot existed:
/// read once by the tick, which moves it into the container.
fn legacy_input(nbt: &Compound) -> Option<Input> {
    Component::from_index(read_int(nbt, EJECTOR_INPUT))
        .map(|component| Input {
            component,
            count: read_int(nbt, EJECTOR_INPUT_COUNT).max(0),
        })
        .filter(|input| input.count > 0)
}

/// Writes the buffer and the bar's counters back (the slot is the container's).
pub(crate) fn write_ejector(nbt: &mut Compound, ejector: &Ejector) {
    write_int(nbt, "energy", ejector.energy());
    write_int(nbt, EJECTOR_PROGRESS, ejector.progress);
    write_int(nbt, EJECTOR_RAMPUP, ejector.rampup);
    write_int(nbt, EJECTOR_COOLDOWN, ejector.cooldown);
}

/// The ejector's declared FE buffer: 400,000 FE, fillable from any side, never
/// drained (`new EnergyStorageComponent(RAIL_EJECTOR_POWER_BUFFER,
/// RAIL_EJECTOR_POWER_BUFFER, 0, …)`).
pub(crate) fn ejector_energy_buffer() -> ModEnergyBuffer {
    ModEnergyBuffer {
        capacity: RAIL_EJECTOR_POWER_BUFFER,
        max_insert: RAIL_EJECTOR_POWER_BUFFER,
        max_extract: 0,
        insert_faces: [true; 6],
        extract_faces: [false; 6],
    }
}

/// One server tick of the ejector: read the container's slot and the counters,
/// progress the bar against the sphere it subscribed to, write both back.
pub(crate) fn ejector_tick(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    entity: &mut ModBlockEntityView<'_>,
) {
    let sky = sky_at(host, level, Machine::Ejector, pos);
    let fields = &mut **entity;
    // 0.2.5 kept the input in the compound; the container is the slot now, so a
    // world saved before this slice moves it across once.
    if fields.items.first().is_none_or(|slot| slot.is_none())
        && let Some(legacy) = legacy_input(&fields.nbt)
        && let Some(stack) = stack_of(&*host, legacy.component, legacy.count)
        && let Some(slot) = fields.items.first_mut()
    {
        *slot = Some(stack);
    }
    for key in [EJECTOR_INPUT, EJECTOR_INPUT_COUNT] {
        let _ = fields.nbt.remove(&key.into());
    }
    let held = fields.items.first().cloned().flatten();
    let id = read_string(&fields.nbt, SPHERE_ID);
    let mut ejector = ejector_of(&fields.nbt);
    ejector.load_stack(slot_input(&*host, held.as_ref()));
    if id.is_empty() {
        // A controller placed without a placer has no sphere; the bar still runs.
        let mut sphere = Sphere::new();
        let _ = ejector.tick(sky, &mut sphere);
    } else {
        let mut spheres = spheres_of(host);
        let shot = ejector.tick(sky, spheres.sphere_mut(&id));
        if matches!(shot, Shot::Fired { .. }) {
            store_spheres(host, spheres);
        }
    }
    // Write the bar's leftovers back to the slot it read: only a component stack
    // is the ejector's input, and its own components (a renamed beam, say) stay.
    let remaining = ejector
        .stack()
        .map(|(_, count)| u32::try_from(count).unwrap_or(1));
    if let Some(slot) = fields.items.first_mut()
        && slot
            .as_ref()
            .is_some_and(|stack| component_of(&*host, stack.item()).is_some())
    {
        match remaining {
            Some(count) => {
                if let Some(stack) = slot.as_mut() {
                    let _ = stack.set_count(count);
                }
            }
            None => *slot = None,
        }
    }
    write_ejector(&mut fields.nbt, &ejector);
    // The menu's data slots the screen reads (the menu declares two): the bar
    // and the buffer in kFE, never the raw 400,000 FE (a data slot is 16-bit
    // on the wire as vanilla's).
    let data = ejector.menu_data();
    if fields.data != data {
        fields.data = data.to_vec();
    }
}

/// The game's item key for one component, by the id the jar registers it under.
fn component_key(host: &dyn Host, component: Component) -> Option<mod_api::ItemKey> {
    host.item_key(&Identifier::parse(component.id()).ok()?)
}

/// Which component `item` is, when it is one of the four.
pub(crate) fn component_of(host: &dyn Host, item: mod_api::ItemKey) -> Option<Component> {
    Component::ALL
        .into_iter()
        .find(|component| component_key(host, *component) == Some(item))
}

/// The slot's reading of a stack: one component kind and its count.
fn slot_input(host: &dyn Host, stack: Option<&ItemStack>) -> Option<(Component, i32)> {
    let stack = stack?;
    let component = component_of(host, stack.item())?;
    let count = i32::try_from(stack.count()).unwrap_or(i32::MAX);
    Some((component, count))
}

/// A component back as the slot's stack.
fn stack_of(host: &dyn Host, component: Component, count: i32) -> Option<ItemStack> {
    ItemStack::new(
        component_key(host, component)?,
        u32::try_from(count).ok().filter(|count| *count > 0)?,
    )
}

/// The ejector's one slot and its menu: the block's container declaration
/// (`ModContainer`), which the game's `ITEMS` capability and the menu both use.
pub(crate) fn ejector_container() -> ModContainer {
    ModContainer {
        slots: 1,
        faces: std::array::from_fn(|_| vec![0]),
        inputs: vec![0],
        outputs: Vec::new(),
        menu: Some(EJECTOR_MENU.to_owned()),
    }
}

/// The menu's client layout: the one machine slot, then the player's inventory.
pub(crate) fn ejector_screen() -> Screen {
    Screen {
        width: 176.0,
        height: 166.0,
        slots: vec![Some([80.0, 20.0])],
        inventory_y: 84.0,
        inventory_x: 8.0,
        ..Screen::default()
    }
}

/// Opens the ejector's menu for `player`, answering the use result when it opened.
pub(crate) fn open_ejector_menu(
    host: &mut dyn ServerHost,
    pos: [i32; 3],
    player: u128,
) -> Option<InteractionResult> {
    let level = level_in_place(host)?;
    let entity = host.block_entity(level, pos)?;
    let player = host.player(player)?;
    player
        .open_menu(host, entity)
        .ok()?
        .then_some(InteractionResult::Consume)
}

/// A click on a shell cell opens its controller's menu: this port's placeholders
/// are full cubes, so the click cannot reach the controller behind them
/// (upstream's split shape is empty in most side cells and leaves it reachable).
pub(crate) fn open_shell_menu(
    host: &mut dyn ServerHost,
    cell: [i32; 3],
    player: u128,
) -> Option<InteractionResult> {
    let level = level_in_place(host)?;
    let controller = shell_controller(host, level, cell)?;
    if machine_at(host, level, controller) != Some(Machine::Ejector) {
        return None;
    }
    open_ejector_menu(host, controller, player)
}

// --- the sphere-percentage advancements (slice 6) ---------------------------------------

/// The mod's criterion: one milestone trigger names one advancement criterion, so a
/// fired trigger always matches (the percentage was decided before firing it).
struct MilestoneTest;

impl CriterionTest for MilestoneTest {
    fn test(&self, _criterion: &dyn CriterionContext) -> Result<bool, CriterionTestError> {
        Ok(true)
    }
}

/// `DysonCubeProject.publishAdvancements` every 200 ticks: each online player with a
/// subscription entry has the sphere they read checked against the six milestones, and
/// each reached milestone's trigger fires (the game awards it with toast, chat and
/// rewards).
pub(crate) fn publish_advancements(host: &mut dyn ServerHost, level: LevelRef) {
    let game_time = level.game_time(host).unwrap_or(0);
    if !publishes_at(game_time) {
        return;
    }
    let spheres = spheres_of(host);
    if spheres.subscribed.is_empty() {
        return;
    }
    for player in host.players().server_players() {
        let name = uuid_text(player.uuid());
        let Some(id) = spheres.subscribed.get(&name) else {
            continue;
        };
        let Some(sphere) = spheres.spheres.get(id) else {
            continue;
        };
        for threshold in milestones_reached(sphere.progress() * 100.0) {
            let Ok(trigger) = Identifier::parse(&milestone_trigger(threshold)) else {
                continue;
            };
            let _ = player.trigger_criterion(host, &trigger, Arc::new(MilestoneTest));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_codec_round_trips_upstreams_saved_form() {
        let mut spheres = Spheres::new();
        spheres.set_beams("a", 17);
        spheres.set_panels("a", 100);
        spheres.add_beams("b", 2);
        spheres.subscribe("10000000-0000-0000-0000-0000000000aa", "a");

        let saved = encode_spheres(&spheres).expect("the store encodes");
        let Some(Tag::Compound(list)) = saved.get(&"spheres".into()) else {
            panic!("upstream saves a `spheres` compound");
        };
        assert!(
            matches!(list.get(&"a".into()), Some(Tag::Compound(_))),
            "each sphere is a compound under its id"
        );
        let Some(Tag::Compound(subs)) = saved.get(&"subscribedPlayers".into()) else {
            panic!("upstream saves a `subscribedPlayers` compound");
        };
        assert!(matches!(
            subs.get(&"10000000-0000-0000-0000-0000000000aa".into()),
            Some(Tag::String(id)) if id.to_string_lossy() == "a"
        ));
        assert_eq!(decode_spheres(&saved).expect("it decodes"), spheres);
    }

    #[test]
    fn an_empty_saved_store_reads_as_no_spheres() {
        assert_eq!(
            decode_spheres(&Compound::new()).expect("an empty store decodes"),
            Spheres::new()
        );
        assert_eq!(
            encode_spheres(&Spheres::new()).expect("an empty store encodes"),
            {
                let mut saved = Compound::new();
                saved.insert("spheres".into(), Tag::Compound(Compound::new()));
                saved.insert("subscribedPlayers".into(), Tag::Compound(Compound::new()));
                saved
            }
        );
    }

    #[test]
    fn a_negative_saved_sphere_reads_as_zero() {
        let mut one = Compound::new();
        write_int(&mut one, "beams", -4);
        write_int(&mut one, "solarPanels", -9);
        let mut list = Compound::new();
        list.insert("x".into(), Tag::Compound(one));
        let mut saved = Compound::new();
        saved.insert("spheres".into(), Tag::Compound(list));
        let spheres = decode_spheres(&saved).expect("it decodes");
        assert_eq!(spheres.sphere("x").expect("x exists").beams, 0);
        assert_eq!(spheres.sphere("x").expect("x exists").solar_panels, 0);
    }

    #[test]
    fn the_controller_position_round_trips() {
        let mut nbt = Compound::new();
        store_controller(&mut nbt, [100, 140, -7]);
        assert_eq!(
            controller_of(&nbt),
            [100, 140, -7],
            "the placeholder's saved controller position"
        );
    }

    #[test]
    fn the_receivers_saved_sphere_id_round_trips() {
        let mut nbt = Compound::new();
        write_string(&mut nbt, SPHERE_ID, "a-uuid");
        assert_eq!(read_string(&nbt, SPHERE_ID), "a-uuid");
        assert_eq!(read_string(&Compound::new(), SPHERE_ID), "");
    }

    #[test]
    fn the_sixteen_placeholders_are_the_upstream_set() {
        assert_eq!(Machine::Receiver.shell([0, 0, 0]).len(), PLACEHOLDERS);
        assert_eq!(PLACEHOLDERS, 16);
    }

    #[test]
    fn the_buffer_is_upstreams_down_only_100m() {
        let buffer = energy_buffer();
        assert_eq!(buffer.capacity, RAY_RECEIVER_POWER_BUFFER);
        assert_eq!(buffer.max_insert, 0);
        assert_eq!(buffer.max_extract, RAY_RECEIVER_EXTRACT_POWER);
        assert_eq!(
            buffer.extract_faces,
            [true, false, false, false, false, false],
            "only the down face (Direction 0) gives"
        );
        assert_eq!(buffer.insert_faces, [false; 6]);
    }

    fn line(literals: &[&str], arguments: &[(&str, CommandArgumentValue)]) -> Invocation {
        let literals = literals
            .iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>();
        let arguments = arguments
            .iter()
            .map(|(name, value)| CommandArgument::new((*name).to_owned(), value.clone()))
            .collect::<Vec<_>>();
        invocation(&literals, &arguments)
    }

    #[test]
    fn the_forms_map_onto_the_runtime() {
        let sphere = "01234567-89ab-cdef-0123-456789abcdef".to_owned();
        assert_eq!(
            line(
                &["dysoncubeproject", "status"],
                &[("pos", CommandArgumentValue::BlockPos([100, 140, -7]))]
            ),
            Invocation::Sphere(SphereOp::Status {
                pos: [100, 140, -7]
            })
        );
        assert_eq!(
            line(
                &["dysoncubeproject", "set", "beams"],
                &[
                    ("sphere", CommandArgumentValue::String(sphere.clone())),
                    ("value", CommandArgumentValue::Integer(17)),
                ]
            ),
            Invocation::Sphere(SphereOp::Set {
                stat: Stat::Beams,
                sphere,
                value: 17,
            })
        );
        assert_eq!(
            line(
                &["dysoncubeproject", "add", "panels"],
                &[
                    ("sphere", CommandArgumentValue::String("other".to_owned())),
                    ("delta", CommandArgumentValue::Integer(-6)),
                ]
            ),
            Invocation::Sphere(SphereOp::Add {
                stat: Stat::Panels,
                sphere: "other".to_owned(),
                value: -6,
            })
        );
        assert_eq!(
            line(
                &["dysoncubeproject", "energy"],
                &[
                    ("pos", CommandArgumentValue::BlockPos([96, 180, 6])),
                    ("value", CommandArgumentValue::Integer(100_000)),
                ]
            ),
            Invocation::Energy {
                pos: [96, 180, 6],
                value: 100_000,
            }
        );
        assert_eq!(
            line(
                &["dysoncubeproject", "subscribe"],
                &[(
                    "sphere",
                    CommandArgumentValue::String("shared-sphere".to_owned())
                )]
            ),
            Invocation::Subscribe {
                sphere: "shared-sphere".to_owned()
            }
        );
        assert_eq!(
            line(&["dysoncubeproject", "unsubscribe"], &[]),
            Invocation::Unsubscribe
        );
    }

    #[test]
    fn another_command_is_left_alone_and_a_short_one_is_usage() {
        assert_eq!(line(&["other"], &[]), Invocation::NotOurs);
        assert_eq!(line(&[], &[]), Invocation::NotOurs);
        assert_eq!(line(&["dysoncubeproject"], &[]), Invocation::Usage);
        assert_eq!(
            line(&["dysoncubeproject", "set", "sails"], &[]),
            Invocation::Usage
        );
        // A registered form with an argument of the wrong kind is a usage error,
        // not a panic and not another command's.
        assert_eq!(
            line(
                &["dysoncubeproject", "status"],
                &[("pos", CommandArgumentValue::Integer(1))]
            ),
            Invocation::Usage
        );
        // An energy form missing its value, or with a non-position, is a usage error.
        assert_eq!(
            line(
                &["dysoncubeproject", "energy"],
                &[("pos", CommandArgumentValue::BlockPos([1, 2, 3]))]
            ),
            Invocation::Usage
        );
        assert_eq!(
            line(
                &["dysoncubeproject", "energy"],
                &[
                    ("pos", CommandArgumentValue::Integer(1)),
                    ("value", CommandArgumentValue::Integer(2)),
                ]
            ),
            Invocation::Usage
        );
        assert_eq!(
            line(
                &["dysoncubeproject", "set", "beams"],
                &[("sphere", CommandArgumentValue::String(String::new()))]
            ),
            Invocation::Usage
        );
        // A subscribe without a sphere, or with an empty one, is a usage error.
        assert_eq!(
            line(&["dysoncubeproject", "subscribe"], &[]),
            Invocation::Usage
        );
        assert_eq!(
            line(
                &["dysoncubeproject", "subscribe"],
                &[("sphere", CommandArgumentValue::String(String::new()))]
            ),
            Invocation::Usage
        );
    }

    #[test]
    fn the_usage_line_is_upstreams() {
        assert!(USAGE.starts_with("Usage: /dysoncubeproject status"));
        assert!(USAGE.contains("set|add beams|panels <sphere> <value>"));
        assert!(USAGE.contains("energy <x> <y> <z> <value>"));
        assert!(USAGE.contains("subscribe <sphere> | unsubscribe"));
    }

    #[test]
    fn the_ejector_counters_round_trip_and_the_slot_is_not_in_the_compound() {
        let mut ejector = Ejector::new();
        ejector.load_stack(Some((Component::BeamPackage, 3)));
        ejector.insert_energy(1_234);
        ejector.progress = 7;
        ejector.rampup = 2;
        ejector.cooldown = 9;
        let mut nbt = Compound::new();
        write_ejector(&mut nbt, &ejector);
        let read = ejector_of(&nbt);
        assert_eq!(read.energy, ejector.energy);
        assert_eq!(read.progress, 7);
        assert_eq!(read.rampup, 2);
        assert_eq!(read.cooldown, 9);
        assert_eq!(
            read.input, None,
            "the slot is the container's, not the compound's"
        );
    }

    #[test]
    fn a_legacy_compound_slot_reads_for_the_one_time_move() {
        let mut nbt = Compound::new();
        write_int(&mut nbt, EJECTOR_INPUT, Component::Beam.index());
        write_int(&mut nbt, EJECTOR_INPUT_COUNT, 4);
        assert_eq!(
            legacy_input(&nbt),
            Some(Input {
                component: Component::Beam,
                count: 4
            })
        );
        // A saved slot with no count is no slot.
        write_int(&mut nbt, EJECTOR_INPUT_COUNT, 0);
        assert_eq!(legacy_input(&nbt), None);
        assert_eq!(legacy_input(&Compound::new()), None);
    }

    #[test]
    fn an_empty_ejector_compound_reads_as_a_fresh_one() {
        assert_eq!(ejector_of(&Compound::new()), Ejector::new());
    }

    #[test]
    fn the_ejector_buffer_takes_from_every_side_and_gives_none() {
        let buffer = ejector_energy_buffer();
        assert_eq!(buffer.capacity, RAIL_EJECTOR_POWER_BUFFER);
        assert_eq!(buffer.max_insert, RAIL_EJECTOR_POWER_BUFFER);
        assert_eq!(buffer.max_extract, 0);
        assert_eq!(buffer.insert_faces, [true; 6]);
        assert_eq!(buffer.extract_faces, [false; 6]);
    }
}
