use horizon_core::nbt::Tag;
use horizon_world::datafix::{self, schema::Ty};

pub enum RecordKind {
    Chunk,
    Entities,
    Poi,
}

// The caller supplies the session target, never a guest-controlled raw version.
// Preserve newer records and avoid resolving generation context for current data.
pub fn upgrade<'a>(
    tag: &mut Tag,
    kind: RecordKind,
    target: i32,
    version: impl FnOnce(&Tag) -> Option<i64>,
    context: impl FnOnce() -> Option<(&'a str, Option<&'a str>)>,
) -> Result<(), &'static str> {
    if target > datafix::CURRENT {
        return Err("unsupported save version");
    }
    let default = if matches!(kind, RecordKind::Poi) {
        1945
    } else {
        -1
    };
    if version(tag).unwrap_or(default) >= i64::from(target) {
        return Ok(());
    }
    let ctx = if matches!(kind, RecordKind::Chunk) {
        let Some(ctx) = context() else { return Ok(()) };
        Some(ctx)
    } else {
        None
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match (kind, ctx) {
        (RecordKind::Chunk, Some((dimension, generator))) => {
            datafix::update_chunk_to(tag, dimension, generator, target)
        }
        (RecordKind::Entities, _) => datafix::update_region_tag_to(Ty::EntityChunk, tag, target),
        (RecordKind::Poi, _) => datafix::update_region_tag_to(Ty::PoiChunk, tag, target),
        (RecordKind::Chunk, None) => {}
    }))
    .map_err(|_| "upgrading an older record failed")
}

/// Player and SavedData roots use different missing-version defaults.
/// Commit a converted copy only after the complete native fix succeeds.
pub fn upgrade_dat(
    tag: &mut Tag,
    ty: Ty,
    default: i32,
    target: i32,
    version: impl FnOnce(&Tag) -> Option<i64>,
) -> Result<(), &'static str> {
    if target > datafix::CURRENT {
        return Err("unsupported save version");
    }
    if version(tag).unwrap_or(i64::from(default)) >= i64::from(target) {
        return Ok(());
    }
    let from = datafix::dynamic::as_int(tag.get("DataVersion"), default);
    let mut fixed = tag.clone();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        datafix::update(ty, &mut fixed, from, target);
        datafix::dynamic::set(&mut fixed, "DataVersion", Tag::Int(target));
    }))
    .map_err(|_| "upgrading an older data file failed")?;
    *tag = fixed;
    Ok(())
}
