//! A player's transmutation state: the EMC they can spend and the items they
//! have learned. Upstream keeps both in one `KnowledgeAttachment`; this is the
//! same split of concerns, on the engine's attachment store.
//!
//! The value is a `u64` EMC count saturated at [`MAX_EMC`] and a sorted,
//! duplicate-free list of item ids. `copy_on_death` is on, as upstream keeps
//! knowledge across a death, and `sync` is on so the transmutation screen can
//! read the balance it shows.

use crate::MAX_EMC;
use mod_api::{
    AttachmentCodec, AttachmentError, AttachmentType, Compound, Holder, Host, ServerHost, Tag,
};

/// What a player knows and how much EMC they hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Knowledge {
    /// Transmutable EMC, saturated at [`MAX_EMC`].
    pub emc: u64,
    /// Learned item ids, sorted and without duplicates.
    pub learned: Vec<String>,
}

impl Knowledge {
    /// Learn `item`; false when it was already known. Sorted insert keeps the
    /// list order stable for the screen and for the saved payload.
    pub fn learn(&mut self, item: &str) -> bool {
        match self.learned.binary_search(&item.to_owned()) {
            Ok(_) => false,
            Err(at) => {
                self.learned.insert(at, item.to_owned());
                true
            }
        }
    }

    /// Whether `item` is learned.
    pub fn knows(&self, item: &str) -> bool {
        self.learned.binary_search_by(|known| known.as_str().cmp(item)).is_ok()
    }

    /// Add `delta` EMC, saturating. Returns how much was actually added.
    pub fn add_emc(&mut self, delta: u64) -> u64 {
        let before = self.emc;
        self.emc = self.emc.saturating_add(delta).min(MAX_EMC);
        self.emc - before
    }

    /// Spend `cost` EMC if the balance covers it.
    pub fn spend(&mut self, cost: u64) -> bool {
        if self.emc < cost {
            return false;
        }
        self.emc -= cost;
        true
    }
}

/// The player attachment. `copy_on_death` keeps knowledge through a death;
/// `sync` sends the value to clients, which needs the codec.
pub const KNOWLEDGE: AttachmentType<Knowledge> = AttachmentType {
    namespace: "projecte",
    name: "knowledge",
    default: Knowledge::default,
    codec: Some(AttachmentCodec {
        encode: encode,
        decode: decode,
    }),
    copy_on_death: true,
    sync: true,
};

/// `{emc: long, learned: string}`, learned joined by newlines: a list of ids
/// in one string keeps the payload small and the order unambiguous.
fn encode(value: &Knowledge) -> Result<Compound, AttachmentError> {
    Ok([
        ("emc".into(), Tag::Long(value.emc as i64)),
        (
            "learned".into(),
            Tag::String(value.learned.join("\n").as_str().into()),
        ),
    ]
    .into())
}

fn decode(saved: &Compound) -> Result<Knowledge, AttachmentError> {
    let Some(Tag::Long(emc)) = saved.get(&"emc".into()) else {
        return Err(AttachmentError::Decode);
    };
    let learned = match saved.get(&"learned".into()) {
        Some(Tag::String(joined)) => joined
            .to_string_lossy()
            .split('\n')
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .collect(),
        Some(_) => return Err(AttachmentError::Decode),
        None => Vec::new(),
    };
    Ok(Knowledge {
        // A saved negative value is not a balance: clamp to nothing rather
        // than wrap.
        emc: (*emc).max(0) as u64,
        learned,
    })
}

/// A player's knowledge on the server. Absent reads the default, which the
/// store then keeps, so a first read is also the insert.
pub fn knowledge(host: &mut dyn ServerHost, uuid: u128) -> Knowledge {
    KNOWLEDGE
        .get(host.attachments(), Holder::Player(uuid))
        .unwrap_or_default()
}

/// Replace a player's knowledge, refusing a stale holder.
pub fn set_knowledge(host: &mut dyn ServerHost, uuid: u128, value: Knowledge) -> bool {
    KNOWLEDGE
        .set(host.attachments(), Holder::Player(uuid), value)
        .is_ok()
}

/// A player's knowledge on whichever side is asking: on a client this is the
/// copy the server synced. `None` when this side has nothing for the player,
/// which a client before the first sync does.
pub fn knowledge_of(host: &mut dyn Host, uuid: u128) -> Option<Knowledge> {
    KNOWLEDGE
        .get_existing(host.attachments(), Holder::Player(uuid))
        .ok()
        .flatten()
}

/// Forget `item` for a player; `Some(true)` when it was known and is now
/// forgotten, `Some(false)` when it was not known, `None` on a refused write.
pub fn unlearn(host: &mut dyn ServerHost, uuid: u128, item: &str) -> Option<bool> {
    let mut value = knowledge(host, uuid);
    let Ok(at) = value.learned.binary_search_by(|known| known.as_str().cmp(item)) else {
        return Some(false);
    };
    value.learned.remove(at);
    set_knowledge(host, uuid, value).then_some(true)
}

/// Add EMC and return the new balance, or `None` when the write was refused.
pub fn add_emc(host: &mut dyn ServerHost, uuid: u128, delta: u64) -> Option<u64> {
    let mut value = knowledge(host, uuid);
    value.add_emc(delta);
    let balance = value.emc;
    set_knowledge(host, uuid, value).then_some(balance)
}

/// Learn `item` for a player; `Some(true)` when this call taught it,
/// `Some(false)` when it was known, `None` when the write was refused.
pub fn learn(host: &mut dyn ServerHost, uuid: u128, item: &str) -> Option<bool> {
    let mut value = knowledge(host, uuid);
    let taught = value.learn(item);
    if !taught {
        return Some(false);
    }
    set_knowledge(host, uuid, value).then_some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knowledge_learns_sorted_and_without_duplicates() {
        let mut k = Knowledge::default();
        assert!(k.learn("minecraft:iron_ingot"));
        assert!(k.learn("minecraft:coal"));
        assert!(!k.learn("minecraft:coal"));
        assert_eq!(
            k.learned,
            vec!["minecraft:coal".to_owned(), "minecraft:iron_ingot".to_owned()]
        );
        assert!(k.knows("minecraft:coal"));
        assert!(!k.knows("minecraft:diamond"));
    }

    #[test]
    fn emc_saturates_and_spends_only_what_is_there() {
        let mut k = Knowledge::default();
        assert_eq!(k.add_emc(10), 10);
        assert_eq!(k.emc, 10);
        assert!(!k.spend(11));
        assert_eq!(k.emc, 10);
        assert!(k.spend(4));
        assert_eq!(k.emc, 6);
        // A value past the ceiling saturates there, and reports only what fit.
        assert_eq!(k.add_emc(MAX_EMC), MAX_EMC - 6);
        assert_eq!(k.emc, MAX_EMC);
        assert_eq!(k.add_emc(1), 0);
    }

    #[test]
    fn the_saved_compound_round_trips() {
        let mut k = Knowledge {
            emc: 1234,
            learned: Vec::new(),
        };
        k.learn("minecraft:coal");
        k.learn("minecraft:iron_ingot");
        let saved = encode(&k).unwrap();
        assert_eq!(decode(&saved).unwrap(), k);
        // No learned key reads as nothing learned, not as a refusal.
        let bare: Compound = [("emc".into(), Tag::Long(7))].into();
        assert_eq!(decode(&bare).unwrap(), Knowledge { emc: 7, learned: Vec::new() });
        // A saved negative balance clamps instead of wrapping.
        let negative: Compound = [("emc".into(), Tag::Long(-9))].into();
        assert_eq!(decode(&negative).unwrap().emc, 0);
        // A missing balance is a refusal: a value with no EMC is not a value.
        let no_emc: Compound = Default::default();
        assert_eq!(decode(&no_emc), Err(AttachmentError::Decode));
    }
}
