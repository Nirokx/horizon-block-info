//! Mobs' health. The client API only answers for the local player's own, so this follows what the
//! server sends the client about every other entity: its synced health and its maximum-health
//! attribute. Pure: packet bytes in, numbers out.
use std::collections::HashMap;

/// `LivingEntity.DATA_HEALTH_ID`'s index, and the serializer of a float.
const HEALTH_INDEX: u8 = 9;
const FLOAT: i32 = 3;
/// How deep a text component's NBT may nest, as the game reads it.
const MAX_DEPTH: usize = 512;

#[derive(Clone, Copy, Default)]
struct Entry {
    health: Option<f32>,
    max: Option<f32>,
}

/// What the server last said of each entity it shows this client.
#[derive(Default)]
pub struct Vitals(HashMap<i32, Entry>);

impl Vitals {
    /// Reads one packet from the server. `max_health` looks up the maximum-health attribute's
    /// number on this connection, asked only when a packet needs it.
    pub fn packet(&mut self, id: &str, body: &[u8], max_health: impl FnOnce() -> Option<i32>) {
        match id {
            "set_entity_data" => {
                if let Some((entity, health)) = health(body) {
                    self.0.entry(entity).or_default().health = Some(health);
                }
            }
            "update_attributes" => {
                if let Some((entity, max)) = max_health().and_then(|a| attribute(body, a)) {
                    self.0.entry(entity).or_default().max = Some(max);
                }
            }
            // An id may be given to another entity without a removal first.
            "add_entity" => {
                if let Some(entity) = Reader(body).varint() {
                    self.0.remove(&entity);
                }
            }
            "remove_entities" => {
                let mut r = Reader(body);
                for _ in 0..r.varint().unwrap_or(0) {
                    let Some(entity) = r.varint() else { break };
                    self.0.remove(&entity);
                }
            }
            // Another level: every entity of the last one is gone.
            "login" | "respawn" => self.0.clear(),
            _ => {}
        }
    }

    /// Entity `entity`'s health and maximum, of a type that has `default_max` at first. A mob
    /// the server said nothing about is at full health, as the game itself takes it.
    pub fn get(&self, entity: u32, default_max: f32) -> [f32; 2] {
        let entry = self.0.get(&(entity as i32)).copied().unwrap_or_default();
        [entry.health.unwrap_or(default_max), entry.max.unwrap_or(default_max)]
    }
}

/// The entity and its health in a `set_entity_data` body, if the packet has it.
fn health(body: &[u8]) -> Option<(i32, f32)> {
    let mut r = Reader(body);
    let entity = r.varint()?;
    loop {
        let index = r.u8()?;
        if index == 0xFF {
            return None;
        }
        let kind = r.varint()?;
        if index == HEALTH_INDEX {
            return (kind == FLOAT).then(|| r.f32()).flatten().map(|h| (entity, h));
        }
        r.skip_value(kind)?;
    }
}

/// The entity and the value of its attribute `wanted` in an `update_attributes` body, with its
/// modifiers applied as `AttributeInstance.calculateValue` does.
fn attribute(body: &[u8], wanted: i32) -> Option<(i32, f32)> {
    let mut r = Reader(body);
    let entity = r.varint()?;
    for _ in 0..r.varint()? {
        let id = r.varint()?;
        let mut base = r.f64()?;
        let (mut of_base, mut of_total) = (1.0, 1.0);
        for _ in 0..r.varint()? {
            let name = r.varint()?;
            r.take(usize::try_from(name).ok()?)?;
            let amount = r.f64()?;
            match r.varint()? {
                0 => base += amount,
                1 => of_base += amount,
                _ => of_total *= 1.0 + amount,
            }
        }
        if id == wanted {
            return Some((entity, (base * of_base * of_total).max(1.0) as f32));
        }
    }
    None
}

/// Reads the protocol's values off the front of a body; None past its end.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }
    fn u8(&mut self) -> Option<u8> {
        self.array::<1>().map(|[b]| b)
    }
    fn f32(&mut self) -> Option<f32> {
        self.array().map(f32::from_be_bytes)
    }
    fn f64(&mut self) -> Option<f64> {
        self.array().map(f64::from_be_bytes)
    }
    fn len(&mut self) -> Option<usize> {
        self.array().map(|b| i32::from_be_bytes(b).max(0) as usize)
    }
    /// A VarInt, or the low half of a VarLong.
    fn varint(&mut self) -> Option<i32> {
        let mut value = 0u64;
        for shift in (0..70).step_by(7) {
            let byte = self.u8()?;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Some(value as i32);
            }
        }
        None
    }
    /// Steps over a synced value of serializer `kind`; None for the ones whose size takes the
    /// game's own tables (items, particles, profiles).
    fn skip_value(&mut self, kind: i32) -> Option<()> {
        match kind {
            // Byte, boolean.
            0 | 8 => self.take(1).map(drop),
            // Numbers, block states, poses, variants and enums.
            1 | 2 | 12 | 14 | 15 | 19..=32 | 35..=38 | 42 | 43 => self.varint().map(drop),
            FLOAT => self.take(4).map(drop),
            4 => {
                let n = self.varint()?;
                self.take(usize::try_from(n).ok()?).map(drop)
            }
            5 => self.skip_nbt(),
            6 => match self.u8()? {
                0 => Some(()),
                _ => self.skip_nbt(),
            },
            // Rotations and vectors, a quaternion, positions, an entity's UUID.
            9 | 39 => self.take(12).map(drop),
            40 => self.take(16).map(drop),
            10 => self.take(8).map(drop),
            11 | 13 => {
                let some = self.u8()? != 0;
                let size = if kind == 11 { 8 } else { 16 };
                self.take(if some { size } else { 0 }).map(drop)
            }
            // Villager type, profession and level.
            18 => (0..3).try_for_each(|_| self.varint().map(drop)),
            _ => None,
        }
    }
    /// Steps over a network NBT tag: its type, no name, its value.
    fn skip_nbt(&mut self) -> Option<()> {
        let kind = self.u8()?;
        self.skip_tag(kind, 0)
    }
    fn skip_tag(&mut self, kind: u8, depth: usize) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        let size = match kind {
            0 => 0,
            1 => 1,
            2 => 2,
            3 | 5 => 4,
            4 | 6 => 8,
            7 => self.len()?,
            8 => usize::from(self.array().map(u16::from_be_bytes)?),
            9 => {
                let kind = self.u8()?;
                let n = self.len()?;
                // A list of end tags has no bytes to run out of.
                if kind != 0 {
                    for _ in 0..n {
                        self.skip_tag(kind, depth + 1)?;
                    }
                }
                0
            }
            10 => {
                loop {
                    let kind = self.u8()?;
                    if kind == 0 {
                        break;
                    }
                    let name = self.array().map(u16::from_be_bytes)?;
                    self.take(usize::from(name))?;
                    self.skip_tag(kind, depth + 1)?;
                }
                0
            }
            11 => self.len()?.checked_mul(4)?,
            12 => self.len()?.checked_mul(8)?,
            _ => return None,
        };
        self.take(size).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX_HEALTH: i32 = 21;

    fn feed(vitals: &mut Vitals, id: &str, body: &[u8]) {
        vitals.packet(id, body, || Some(MAX_HEALTH));
    }

    /// Entity 300's data: `before`, then health 7.5 and the end.
    fn data(before: &[u8]) -> Vec<u8> {
        let mut body = vec![0xAC, 0x02];
        body.extend_from_slice(before);
        body.extend_from_slice(&[9, 3]);
        body.extend_from_slice(&7.5f32.to_be_bytes());
        body.push(0xFF);
        body
    }

    #[test]
    fn health_is_found_behind_a_custom_name() {
        let mut before = vec![0, 0, 0x20, 1, 1, 0xAC, 0x02];
        // Index 2, an optional component that is there: {text: "Bo", extra: [""], bold: 1b}.
        before.extend_from_slice(&[2, 6, 1, 10]);
        before.extend_from_slice(b"\x08\x00\x04text\x00\x02Bo");
        before.extend_from_slice(b"\x09\x00\x05extra\x08\x00\x00\x00\x01\x00\x00");
        before.extend_from_slice(b"\x01\x00\x04bold\x01\x00");
        before.extend_from_slice(&[3, 8, 1, 6, 20, 0]);
        assert_eq!(health(&data(&before)), Some((300, 7.5)));
    }

    #[test]
    fn other_or_broken_data_gives_no_health() {
        // No health, an item before it, a float of another kind, and a body cut short.
        assert_eq!(health(&[1, 0, 0, 0, 0xFF]), None);
        assert_eq!(health(&data(&[8, 7, 1, 1, 0, 0])), None);
        assert_eq!(health(&[1, 9, 1, 5, 0xFF]), None);
        let whole = data(&[]);
        for end in 0..whole.len() - 1 {
            assert_eq!(health(&whole[..end]), None);
        }
    }

    fn attributes(modifiers: &[(f64, u8)]) -> Vec<u8> {
        let mut body = vec![5, 2];
        // Another attribute first, with a modifier to step over.
        body.push(3);
        body.extend_from_slice(&1.0f64.to_be_bytes());
        body.extend_from_slice(b"\x01\x05mod:a");
        body.extend_from_slice(&9.0f64.to_be_bytes());
        body.push(0);
        body.push(MAX_HEALTH as u8);
        body.extend_from_slice(&20.0f64.to_be_bytes());
        body.push(modifiers.len() as u8);
        for (amount, operation) in modifiers {
            body.extend_from_slice(b"\x05mod:b");
            body.extend_from_slice(&amount.to_be_bytes());
            body.push(*operation);
        }
        body
    }

    #[test]
    fn modifiers_apply_whatever_their_order() {
        assert_eq!(attribute(&attributes(&[]), MAX_HEALTH), Some((5, 20.0)));
        // (20 + 10) * (1 + 0.5 + 0.5) * (1 + 1)
        let mixed = [(1.0, 2), (0.5, 1), (10.0, 0), (0.5, 1)];
        assert_eq!(attribute(&attributes(&mixed), MAX_HEALTH), Some((5, 120.0)));
        assert_eq!(attribute(&attributes(&mixed), 99), None);
    }

    #[test]
    fn a_mob_is_followed_until_it_goes() {
        let mut v = Vitals::default();
        assert_eq!(v.get(300, 10.0), [10.0, 10.0]);
        feed(&mut v, "set_entity_data", &data(&[]));
        assert_eq!(v.get(300, 10.0), [7.5, 10.0]);
        feed(&mut v, "update_attributes", &attributes(&[]));
        assert_eq!(v.get(5, 10.0), [10.0, 20.0]);
        // The id goes to a new mob.
        feed(&mut v, "add_entity", &[0xAC, 0x02, 0, 0]);
        assert_eq!(v.get(300, 10.0), [10.0, 10.0]);
        feed(&mut v, "remove_entities", &[2, 0xAC, 0x02, 5]);
        assert_eq!(v.get(5, 10.0), [10.0, 10.0]);
        feed(&mut v, "set_entity_data", &data(&[]));
        feed(&mut v, "respawn", &[]);
        assert_eq!(v.get(300, 10.0), [10.0, 10.0]);
    }
}
