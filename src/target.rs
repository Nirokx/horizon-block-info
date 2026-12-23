//! What the crosshair is on, read from the game into the runtime's plain `Target`.
use crate::runtime::{self, Config, Target};
use crate::vitals::Vitals;
use mod_api::{
    BlockState, ClientHost, CrosshairTarget, EntityRef, Hand, HostBlockStates, Identifier,
};

const MAX_HEALTH: &str = "minecraft:max_health";
/// Living, but not mobs: looked past, as every other entity is.
const NOT_MOBS: [&str; 4] = [
    "minecraft:player",
    "minecraft:mannequin",
    "minecraft:armor_stand",
    "minecraft:ender_dragon",
];

/// The nearest mob before the targeted block, else that block; None for neither.
pub fn read(host: &dyn ClientHost, cfg: &Config, vitals: &Vitals) -> Option<Target> {
    match host.crosshair_target()? {
        CrosshairTarget::Block { pos, state, .. } => {
            Some(block(host, cfg, [pos.x, pos.y, pos.z], state))
        }
        CrosshairTarget::Entity { entity, .. } => {
            let mob = cfg.entities.then(|| mob(host, vitals, entity)).flatten();
            mob.or_else(|| behind(host, cfg))
        }
        _ => None,
    }
}

/// The language's name (`block.minecraft.grass_block`), else one made from the id.
fn name(host: &dyn ClientHost, kind: &str, id: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    host.translate(&format!("{kind}.{ns}.{}", path.replace('/', ".")))
        .unwrap_or_else(|| runtime::pretty(id))
}

fn mob(host: &dyn ClientHost, vitals: &Vitals, entity: EntityRef) -> Option<Target> {
    let id = entity.kind(host)?.id(host);
    if NOT_MOBS.contains(&id.as_str()) {
        return None;
    }
    // Only living entities have one.
    let max = host.entity_type_default_attribute(&id, MAX_HEALTH)?;
    let egg = format!("{id}_spawn_egg");
    let known = Identifier::parse(&egg).is_ok_and(|egg| host.item_key(&egg).is_some());
    Some(Target {
        name: name(host, "entity", &id),
        icon: known.then_some(egg),
        health: Some(vitals.get(entity.id(), max as f32)),
        id,
        ..Default::default()
    })
}

/// The block behind an entity the box doesn't show, within the player's reach.
fn behind(host: &dyn ClientHost, cfg: &Config) -> Option<Target> {
    let (distance, hit) = host.view_hit()?;
    let player = host.living(host.local_player()?.entity())?;
    let reach = player.attribute_value(host, "minecraft:block_interaction_range")?;
    if f64::from(distance) > reach {
        return None;
    }
    let pos = [hit.block_x, hit.block_y, hit.block_z];
    let state = host.level(host.dimension())?.block_state(host, pos)?;
    Some(block(host, cfg, pos, state))
}

fn block(host: &dyn ClientHost, cfg: &Config, pos: [i32; 3], state: BlockState) -> Target {
    let key = state.block();
    let id = key.id(host);
    let blocks = host.block_states();
    let tagged = |tag: &str| host.block_in_tag(key, tag) == Some(true);
    let mut states = Vec::new();
    // Refused only for a state the game doesn't know, which the crosshair can't be on.
    let _ = state.visit_properties(&blocks, |k, v| states.push((k.to_owned(), v.to_owned())));
    let harvestable = cfg.harvestable.then(|| {
        !blocks.requires_correct_tool(state).unwrap_or(false)
            || host
                .local_held_stack(Hand::Main)
                .and_then(|held| blocks.is_correct_tool_for_drops(state, &held))
                .unwrap_or(false)
    });
    Target {
        name: name(host, "block", &id),
        icon: host
            .block_item(key)
            .map(|item| item.id(host))
            .filter(|item| item != "minecraft:air"),
        tool: runtime::tool(tagged),
        harvestable,
        hardness: blocks.destroy_speed(state),
        growth: runtime::growth(&id, &states, tagged("minecraft:crops")),
        states,
        pos: Some(pos),
        id,
        ..Default::default()
    }
}
