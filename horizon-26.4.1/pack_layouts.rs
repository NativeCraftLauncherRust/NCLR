//! Per-release play packet numbering. Packet bodies still use the checked
//! codec for the selected wire protocol. Only new wire aliases may opt into fixed outer lengths.
use super::{number, profile};
#[path = "pack_runs.rs"]
pub(crate) mod pack_runs;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

#[derive(Default)]
pub struct Layouts(
    BTreeMap<i32, Layout>,
    BTreeMap<i32, Modern>,
    BTreeMap<i32, String>,
    BTreeMap<i32, Prefix>,
    BTreeMap<i32, crate::frame::PackCompression>,
);

#[derive(Clone, Copy, Debug)]
pub(crate) enum Prefix {
    Big,
    Little,
}
impl Prefix {
    pub(crate) fn encode(self, len: usize) -> [u8; 3] {
        debug_assert!(len <= crate::frame::MAX_FRAME);
        let [a, b, c, _] = (len as u32).to_le_bytes();
        match self {
            Self::Little => [a, b, c],
            Self::Big => [c, b, a],
        }
    }
    pub(crate) fn header(self, bytes: &[u8]) -> crate::Result<Option<(usize, usize)>> {
        let [a, b, c, ..] = bytes else {
            return Ok(None);
        };
        let size = match self {
            Self::Little => [*a, *b, *c, 0],
            Self::Big => [*c, *b, *a, 0],
        };
        let len = u32::from_le_bytes(size) as usize;
        if len == 0 || len > crate::frame::MAX_FRAME {
            return Err(crate::Error::new("invalid fixed frame length"));
        }
        Ok(Some((3, len)))
    }
}
pub(crate) fn prefix(wire: i32) -> Option<Prefix> {
    ACTIVE.get()?.3.get(&wire).copied()
}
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

pub type Fields = Vec<(i32, Vec<(String, i32)>)>;
type Programs = BTreeMap<i32, Vec<(String, i32)>>;

fn compile(rows: &Fields, v4: bool, known: impl Fn(i32) -> bool) -> Result<Programs, String> {
    let mut programs = Programs::new();
    for (id, ops) in rows {
        if !known(*id)
            || ops.is_empty()
            || ops.len() > 32
            || programs.insert(*id, ops.clone()).is_some()
        {
            return Err("invalid packet field layout".into());
        }
        for (op, n) in ops {
            match op.as_str() {
                "copy" if (1..=65536).contains(n) => (),
                "expect_u8" | "emit_u8" if (0..=255).contains(n) => (),
                "varint_to_i32" | "i32_to_varint" if *n == 0 => (),
                "emit_varint" => (),
                "varlong_to_i64" | "i64_to_varlong" | "zigzag_decode" | "zigzag_encode"
                    if v4 && *n == 0 =>
                {
                    ()
                }
                "bytes_varint_to_u16" | "bytes_u16_to_varint" if v4 && (1..=65535).contains(n) => {
                    ()
                }
                _ => return Err("invalid field operation".into()),
            }
        }
    }
    Ok(programs)
}

fn transform(data: &[u8], ops: &[(String, i32)]) -> crate::Result<Vec<u8>> {
    let mut r = Reader::new(data);
    let mut w = Writer::new();
    for (op, n) in ops {
        match op.as_str() {
            "copy" => w.bytes(r.bytes(*n as usize)?),
            "expect_u8" => {
                if r.u8()? != *n as u8 {
                    return Err(crate::Error::new("version field mismatch"));
                }
            }
            "emit_u8" => w.u8(*n as u8),
            "emit_varint" => w.varint(*n),
            "varlong_to_i64" => w.i64(r.varlong()?),
            "i64_to_varlong" => w.varlong(r.i64()?),
            "zigzag_decode" => {
                let x = r.varint()? as u32;
                w.varint(((x >> 1) as i32) ^ -((x & 1) as i32))
            }
            "zigzag_encode" => {
                let x = r.varint()?;
                w.varint((x << 1) ^ (x >> 31))
            }
            "bytes_varint_to_u16" | "bytes_u16_to_varint" => {
                let short = op == "bytes_varint_to_u16";
                let len = if short {
                    r.varint()?
                } else {
                    i32::from(r.u16()?)
                };
                if !(0..=*n).contains(&len) {
                    return Err(crate::Error::new("version byte field length"));
                }
                let bytes = r.bytes(len as usize)?;
                if short {
                    w.u16(len as u16)
                } else {
                    w.varint(len)
                }
                w.bytes(bytes);
            }
            "varint_to_i32" => w.i32(r.varint()?),
            "i32_to_varint" => w.varint(r.i32()?),
            _ => return Err(crate::Error::new("invalid field operation")),
        }
    }
    w.bytes(r.rest());
    Ok(w.data)
}

#[derive(Default)]
pub(crate) struct Modern {
    inbound: Programs,
    outbound: Programs,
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
    pub(crate) fn decode(&self, id: i32, body: Vec<u8>) -> crate::Result<(i32, Vec<u8>)> {
        let base = self.receive(id);
        Ok((
            base,
            match self.inbound.get(&base) {
                Some(ops) => transform(&body, ops)?,
                None => body,
            },
        ))
    }
    pub(crate) fn send(&self, body: &mut Vec<u8>) -> crate::Result<()> {
        if self.outgoing.is_empty() && self.outbound.is_empty() {
            return Ok(());
        }
        let mut reader = Reader::new(body);
        let old = reader.varint()?;
        if self.outgoing.contains_key(&old) || self.outbound.contains_key(&old) {
            let new = self.outgoing.get(&old).copied().unwrap_or(old);
            let mut writer = Writer::new();
            writer.varint(new);
            match self.outbound.get(&old) {
                Some(ops) => writer.bytes(&transform(reader.rest(), ops)?),
                None => writer.bytes(reader.rest()),
            }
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

pub(crate) fn compression(wire: i32) -> Option<crate::frame::PackCompression> {
    ACTIVE.get()?.4.get(&wire).copied()
}
impl Layouts {
    pub fn set_runs(&mut self, wire: i32, min: u8, steps: &[(String, u8)]) -> Result<(), String> {
        if !self.2.contains_key(&wire) || !(3..=16).contains(&min) || steps.len() > 4 {
            return Err("invalid run codec".into());
        }
        let mut filters = [0i8; 4];
        for (slot, (op, stride)) in filters.iter_mut().zip(steps) {
            if !(1..=64).contains(stride) {
                return Err("invalid stride".into());
            }
            *slot = match op.as_str() {
                "delta" => *stride as i8,
                "xor" => -(*stride as i8),
                _ => return Err("invalid byte filter".into()),
            };
        }
        self.4.insert(
            wire,
            crate::frame::PackCompression {
                wrapped: false,
                level: 0,
                runs: Some((min, filters)),
            },
        );
        Ok(())
    }
    pub fn set_compression(&mut self, wire: i32, codec: &str, level: u8) -> Result<(), String> {
        if !self.2.contains_key(&wire)
            || !(1..=9).contains(&level)
            || !matches!(codec, "zlib" | "deflate")
        {
            return Err("unsupported compression profile".into());
        }
        self.4.insert(
            wire,
            crate::frame::PackCompression {
                wrapped: codec == "zlib",
                level,
                runs: None,
            },
        );
        Ok(())
    }
    pub fn framing(&mut self, wire: i32, name: &str) -> Result<(), String> {
        if !self.2.contains_key(&wire) {
            return Err("framing requires a new wire alias".into());
        }
        let mode = match name {
            "u24be" => Prefix::Big,
            "u24le" => Prefix::Little,
            _ => return Err("unknown framing".into()),
        };
        self.3.insert(wire, mode);
        Ok(())
    }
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
            inbound: Programs::new(),
            outbound: Programs::new(),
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
                inbound: Programs::new(),
                outbound: Programs::new(),
                incoming: swaps(incoming, |id| v.clientbound_id(State::Play, id).is_some())?,
                outgoing: swaps(outgoing, |id| {
                    v.serverbound_id_up(State::Play, id).is_some()
                })?,
            },
        );
        Ok(())
    }

    pub fn fields(
        &mut self,
        wire: i32,
        input: &Fields,
        output: &Fields,
        v4: bool,
    ) -> Result<(), String> {
        let alias = self.2.contains_key(&wire);
        let m = self.1.get_mut(&wire).ok_or("missing modern layout")?;
        let v = ServerVersion::from_protocol(wire);
        m.inbound = compile(input, v4, |id| {
            if alias {
                crate::ids::name(State::Play, crate::Direction::Clientbound, id).is_some()
            } else {
                v.is_some_and(|v| v.clientbound_id(State::Play, id).is_some())
            }
        })?;
        m.outbound = compile(output, v4, |id| {
            if alias {
                crate::ids::name(State::Play, crate::Direction::Serverbound, id).is_some()
            } else {
                v.is_some_and(|v| v.serverbound_id_up(State::Play, id).is_some())
            }
        })?;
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
    fn fixed_headers() {
        for prefix in [Prefix::Big, Prefix::Little] {
            for n in [1, 127, 128, 65536, crate::frame::MAX_FRAME] {
                let bytes = prefix.encode(n);
                assert_eq!(prefix.header(&bytes[..2]).unwrap(), None);
                assert_eq!(prefix.header(&bytes).unwrap(), Some((3, n)));
            }
            assert!(prefix.header(&[255; 3]).is_err());
            assert!(prefix.header(&[0; 3]).is_err());
        }
        assert_eq!(Prefix::Big.encode(258), [0, 1, 2]);
        assert_eq!(Prefix::Little.encode(258), [2, 1, 0]);
    }
    #[test]
    fn codec_roundtrip() {
        let read = vec![
            ("varlong_to_i64".into(), 0),
            ("zigzag_decode".into(), 0),
            ("bytes_varint_to_u16".into(), 3),
        ];
        let write = vec![
            ("i64_to_varlong".into(), 0),
            ("zigzag_encode".into(), 0),
            ("bytes_u16_to_varint".into(), 3),
        ];
        let bytes = [172, 2, 3, 2, 42, 22, 99];
        assert_eq!(
            transform(&transform(&bytes, &read).unwrap(), &write).unwrap(),
            bytes
        );
        assert!(transform(&[1, 1, 4, 1, 2, 3, 4], &read).is_err());
        assert!(transform(&[1, 1, 2, 1], &read).is_err());
    }
    #[test]
    fn fields_roundtrip() {
        let ops = vec![("expect_u8".into(), 7), ("varint_to_i32".into(), 0)];
        assert!(transform(&[6], &ops).is_err());
        assert!(transform(&[7, 128], &ops).is_err());
        let b = transform(&[7, 172, 2, 19], &ops).unwrap();
        assert_eq!(b, [0, 0, 1, 44, 19]);
        assert_eq!(
            transform(&b, &[("emit_u8".into(), 7), ("i32_to_varint".into(), 0)]).unwrap(),
            [7, 172, 2, 19]
        );
    }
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
