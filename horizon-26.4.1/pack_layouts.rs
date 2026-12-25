//! Per-release play packet numbering. Packet bodies still use the checked
//! codec for the selected wire protocol. No login or framing overrides.
use super::{number, profile};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

#[derive(Default)]
pub struct Layouts(
    BTreeMap<i32, Layout>,
    BTreeMap<i32, Modern>,
    BTreeMap<i32, String>,
);

pub fn compatible_wire(wire: i32) -> bool {
    ACTIVE.get().is_some_and(|l| l.2.contains_key(&wire))
}
pub fn extra_versions() -> impl Iterator<Item = (i32, &'static str)> {
    ACTIVE.get().into_iter().flat_map(|l| {
        l.2.iter()
            .rev()
            .map(|(&wire, label)| (wire, label.as_str()))
    })
}

use crate::{
    State,
    adapter::ServerVersion,
    buf::{Reader, Writer},
};

pub(crate) struct Modern {
    incoming: BTreeMap<i32, i32>,
    outgoing: BTreeMap<i32, i32>,
}

fn swaps(pairs: &[(i32, i32)], known: impl Fn(i32) -> bool) -> Result<BTreeMap<i32, i32>, String> {
    let mut ids = BTreeMap::new();
    for &(a, b) in pairs {
        if a == b
            || !known(a)
            || !known(b)
            || ids.insert(a, b).is_some()
            || ids.insert(b, a).is_some()
        {
            return Err("invalid or overlapping play packet swap".into());
        }
    }
    Ok(ids)
}

pub(crate) fn modern(protocol: i32, state: State) -> Option<&'static Modern> {
    if state != State::Play {
        return None;
    }
    ACTIVE.get()?.1.get(&protocol)
}

impl Modern {
    pub(crate) fn receive(&self, id: i32) -> i32 {
        self.incoming.get(&id).copied().unwrap_or(id)
    }
    pub(crate) fn send(&self, body: &mut Vec<u8>) -> crate::Result<()> {
        if self.outgoing.is_empty() {
            return Ok(());
        }
        let mut reader = Reader::new(body);
        let old = reader.varint()?;
        if let Some(&new) = self.outgoing.get(&old) {
            let mut writer = Writer::new();
            writer.varint(new);
            writer.bytes(reader.rest());
            *body = writer.data;
        }
        Ok(())
    }
}

struct Layout {
    incoming: Vec<Option<&'static str>>,
    outgoing: BTreeMap<&'static str, i32>,
}

static ACTIVE: OnceLock<Layouts> = OnceLock::new();

fn reorder(
    original: &'static [&'static str],
    moves: &[(String, u16)],
) -> Result<Vec<Option<&'static str>>, String> {
    // Apply all assignments simultaneously, so swaps and cycles work.
    let mut slots: Vec<_> = original
        .iter()
        .copied()
        .map(|name| (!name.is_empty()).then_some(name))
        .collect();
    let mut sources = BTreeSet::new();
    let mut targets = BTreeSet::new();
    let mut pending = Vec::new();
    for (name, to) in moves {
        let from = number(original, name).ok_or("unknown packet name")? as usize;
        let to = usize::from(*to);
        if name.is_empty()
            || to > 511
            || !sources.insert(from)
            || !targets.insert(to)
            || original.iter().filter(|&&n| n == name.as_str()).count() != 1
        {
            return Err("invalid or ambiguous packet move".into());
        }
        pending.push((original[from], to));
        slots[from] = None;
    }
    for (name, to) in pending {
        if to >= slots.len() {
            slots.resize(to + 1, None);
        }
        if slots[to].replace(name).is_some() {
            return Err("packet id already in use".into());
        }
    }
    Ok(slots)
}

impl Layouts {
    pub fn add(
        &mut self,
        p: i32,
        incoming: &[(String, u16)],
        outgoing: &[(String, u16)],
    ) -> Result<(), String> {
        let source = profile(p)
            .filter(|_| p < 764)
            .ok_or("no legacy play codec")?;
        if self.0.contains_key(&p) {
            return Err("duplicate packet layout".into());
        }
        let incoming = reorder(source.incoming, incoming)?;
        let mut ids = BTreeMap::new();
        for (id, name) in reorder(source.outgoing, outgoing)?.into_iter().enumerate() {
            if let Some(name) = name {
                ids.entry(name).or_insert(id as i32);
            }
        }
        self.0.insert(
            p,
            Layout {
                incoming,
                outgoing: ids,
            },
        );
        Ok(())
    }

    pub fn add_compatible(
        &mut self,
        wire: i32,
        label: &str,
        incoming: &[(i32, i32)],
        outgoing: &[(i32, i32)],
    ) -> Result<(), String> {
        if wire <= crate::PROTOCOL_VERSION
            || wire > 65535
            || super::supported(wire)
            || self.1.contains_key(&wire)
            || label.is_empty()
        {
            return Err("invalid compatible wire".into());
        }
        let valid = |dir, id| crate::ids::name(State::Play, dir, id).is_some();
        let layout = Modern {
            incoming: swaps(incoming, |id| valid(crate::Direction::Clientbound, id))?,
            outgoing: swaps(outgoing, |id| valid(crate::Direction::Serverbound, id))?,
        };
        self.2.insert(wire, label.to_owned());
        self.1.insert(wire, layout);
        Ok(())
    }

    pub fn add_modern(
        &mut self,
        wire: i32,
        incoming: &[(i32, i32)],
        outgoing: &[(i32, i32)],
    ) -> Result<(), String> {
        let v = ServerVersion::from_protocol(wire)
            .filter(|&v| v != ServerVersion::Current)
            .ok_or("no translated codec")?;
        if self.1.contains_key(&wire) {
            return Err("duplicate swaps".into());
        }
        self.1.insert(
            wire,
            Modern {
                incoming: swaps(incoming, |id| v.clientbound_id(State::Play, id).is_some())?,
                outgoing: swaps(outgoing, |id| {
                    v.serverbound_id_up(State::Play, id).is_some()
                })?,
            },
        );
        Ok(())
    }

    pub fn activate(self) -> Result<(), String> {
        ACTIVE
            .set(self)
            .map_err(|_| "packet layout already active".to_owned())
    }
}

impl super::Bridge {
    pub(super) fn incoming_name(&self, id: i32) -> Option<&'static str> {
        match ACTIVE.get().and_then(|all| all.0.get(&self.p)) {
            Some(layout) => layout.incoming.get(id as usize).copied().flatten(),
            None => super::by_id(self.profile.incoming, id),
        }
    }

    pub(super) fn outgoing_id(&self, name: &str) -> Option<i32> {
        match ACTIVE.get().and_then(|all| all.0.get(&self.p)) {
            Some(layout) => layout.outgoing.get(name).copied(),
            None => number(self.profile.outgoing, name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modern_swaps_preserve_payloads() {
        let mut layouts = Layouts::default();
        layouts
            .add_compatible(800, "fixture", &[(2, 3)], &[(1, 2)])
            .unwrap();
        assert_eq!(layouts.1[&800].receive(2), 3);
        assert!(layouts.add_compatible(779, "native", &[], &[]).is_err());
        layouts.add_modern(777, &[(1, 2)], &[(3, 4)]).unwrap();
        let table = &layouts.1[&777];
        assert_eq!(table.receive(1), 2);
        assert_eq!(table.receive(2), 1);
        let mut body = vec![3, 42, 255, 0];
        table.send(&mut body).unwrap();
        assert_eq!(body, [4, 42, 255, 0]);
        assert!(layouts.add_modern(779, &[(0, 1)], &[]).is_err());
        assert!(swaps(&[(1, 2), (2, 3)], |_| true).is_err());
    }
    #[test]
    fn simultaneous_and_sparse_packet_changes() {
        let mut layouts = Layouts::default();
        layouts
            .add(
                47,
                &[("update_time".into(), 4), ("entity_equipment".into(), 3)],
                &[("arm_animation".into(), 200)],
            )
            .unwrap();
        let layout = &layouts.0[&47];
        assert_eq!(layout.incoming[4], Some("update_time"));
        assert_eq!(layout.incoming[3], Some("entity_equipment"));
        assert_eq!(layout.outgoing["arm_animation"], 200);
        assert_eq!(layout.outgoing["chat"], 1);
        assert!(layouts.add(47, &[], &[]).is_err());
        assert!(layouts.add(779, &[], &[]).is_err());
        assert!(reorder(&["a", "b"], &[("b".into(), 0)]).is_err());
        assert!(reorder(&["a"], &[("bad".into(), 1)]).is_err());
    }
}
