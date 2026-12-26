//! Infer bounded, static state spaces from passive JAR assets. A Fabric
//! registry entry identifies a block, but carries neither its state count
//! nor the enumeration order of its properties.
use horizon_assets::blockstate::{BlockStateFile, Condition};
use horizon_mod_package::content::StateProperty;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const MAX_STATES_PER_JAR: usize = 16_384;
pub(super) const MAX_STATES_PER_BLOCK: usize = 4096;
pub(super) const MAX_PROPERTIES: usize = 12;
pub(super) const MAX_VALUES: usize = 256;
type Domains = BTreeMap<String, BTreeSet<String>>;
pub(super) type Properties = BTreeMap<String, StateProperty>;
type Selector = BTreeMap<String, String>;

pub(super) fn token(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn note(domains: &mut Domains, key: &str, value: &str) -> Option<()> {
    if !token(key) || !token(value) {
        return None;
    }
    let values = domains.entry(key.to_owned()).or_default();
    values.insert(value.to_owned());
    (values.len() <= MAX_VALUES && domains.len() <= MAX_PROPERTIES).then_some(())
}

fn condition(domains: &mut Domains, when: &Condition) -> Option<()> {
    match when {
        Condition::And(parts) | Condition::Or(parts) => {
            if parts.is_empty() {
                return None;
            }
            for part in parts {
                condition(domains, part)?;
            }
        }
        Condition::Properties(props) => {
            for (key, terms) in props {
                for term in terms {
                    note(domains, key, &term.value)?;
                }
            }
        }
    }
    Some(())
}

fn property(key: &str, values: BTreeSet<String>) -> Option<StateProperty> {
    if values
        .iter()
        .all(|v| matches!(v.as_str(), "true" | "false"))
    {
        // Multipart often tests only the positive branch of a boolean.
        return Some(StateProperty::Boolean);
    }
    if values.len() < 2 || key == "waterlogged" {
        return None;
    }
    let mut values: Vec<_> = values.into_iter().collect();
    if values.iter().any(|v| v.bytes().all(|b| b.is_ascii_digit())) {
        let mut numbers = Vec::new();
        for value in &values {
            let n = value.parse::<i32>().ok()?;
            if n.to_string() != *value {
                return None;
            }
            numbers.push(n);
        }
        numbers.sort_unstable();
        if numbers.windows(2).any(|w| w[1] - w[0] != 1) {
            return None;
        }
        values = numbers.into_iter().map(|n| n.to_string()).collect();
    }
    Some(StateProperty::Enum { values })
}

/// Variant selectors may omit a property when all its values draw alike.
/// Expand only those wildcards and require each tuple exactly once. The
/// common case of full, distinct selectors only needs a cardinality check.
fn covers(rows: &BTreeSet<Selector>, properties: &Properties, count: usize) -> bool {
    if rows.iter().all(|row| row.len() == properties.len()) {
        return rows.len() == count;
    }
    let mut covered = vec![false; count];
    let domains: Vec<_> = properties.iter().map(|(k, p)| (k, p.values())).collect();
    for row in rows {
        let mut indices = vec![0];
        for &(key, ref values) in &domains {
            let n = values.len();
            if let Some(value) = row.get(key) {
                let Some(digit) = values.iter().position(|v| *v == value) else {
                    return false;
                };
                for i in &mut indices {
                    *i = *i * n + digit;
                }
            } else {
                indices = indices
                    .into_iter()
                    .flat_map(|i| i * n..(i + 1) * n)
                    .collect();
            }
        }
        for index in indices {
            if std::mem::replace(&mut covered[index], true) {
                return false;
            }
        }
    }
    covered.into_iter().all(|v| v)
}

pub(super) fn infer(bytes: &[u8]) -> Option<(Properties, usize)> {
    infer_declared(bytes, None)
}

pub(super) fn infer_declared(
    bytes: &[u8],
    declared: Option<&super::layouts::Domains>,
) -> Option<(Properties, usize)> {
    // Enforce the JSON depth limit before the recursive multipart decoder.
    if bytes.len() > 512 * 1024 {
        return None;
    }
    let text = std::str::from_utf8(bytes)
        .ok()?
        .trim_start_matches('\u{feff}');
    serde_json::from_str::<serde_json::Value>(text).ok()?;
    let BlockStateFile::Vanilla(definition) = BlockStateFile::from_json(text).ok()? else {
        return None;
    };
    let mut domains = Domains::new();
    let mut rows = BTreeSet::new();
    let mut parts = 0;
    match (definition.variants, definition.multipart) {
        (Some(variants), None) => {
            if variants.len() > MAX_STATES_PER_BLOCK {
                return None;
            }
            for (selector, _) in variants {
                let mut row = BTreeMap::new();
                if !selector.is_empty() {
                    for term in selector.split(',') {
                        let (key, value) = term.split_once('=')?;
                        note(&mut domains, key, value)?;
                        if row.insert(key.to_owned(), value.to_owned()).is_some() {
                            return None;
                        }
                    }
                }
                if !rows.insert(row) {
                    return None;
                }
            }
        }
        (None, Some(selectors)) => {
            parts = selectors.len();
            for selector in selectors {
                if let Some(when) = selector.condition {
                    condition(&mut domains, &when)?;
                }
            }
            if domains.is_empty() {
                return None;
            }
        }
        _ => return None,
    }
    if let Some(declared) = declared {
        // An unmentioned value in multipart selects none of the matching
        // parts. An unmentioned property in a variant is a wildcard.
        for (key, values) in &domains {
            let full = declared.get(key)?;
            if !values.iter().all(|v| full.contains(v)) {
                return None;
            }
        }
        for (key, values) in declared {
            for value in values {
                note(&mut domains, key, value)?;
            }
        }
    }
    let mut properties = Properties::new();
    let mut count = 1usize;
    for (key, values) in domains {
        let prop = property(&key, values)?;
        count = count.checked_mul(prop.values().len())?;
        if count > MAX_STATES_PER_BLOCK {
            return None;
        }
        properties.insert(key, prop);
    }
    if (!rows.is_empty() && !covers(&rows, &properties, count)) || parts * count > 131_072 {
        return None;
    }
    Some((properties, count))
}

/// Index vanilla enum domains by their complete set of serialized values.
/// A conflicting order is unusable. JSON key order, file names and block
/// identifiers never decide the wire ordinal.
#[derive(Default)]
pub(crate) struct StateOrders {
    enums: BTreeMap<Vec<String>, Vec<String>>,
    pub(super) declared: BTreeMap<String, super::layouts::Domains>,
}

fn integer_order(values: &[String]) -> bool {
    let Some(lo) = values.first().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    values.iter().enumerate().all(|(i, v)| {
        lo.checked_add(i as u32).is_some_and(|n| n.to_string() == *v)
    })
}

impl StateOrders {
    pub(crate) fn observe<'a>(&mut self, properties: impl Iterator<Item = (&'a str, &'a str)>) {
        let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (key, value) in properties {
            if matches!(value, "true" | "false") || value.parse::<i32>().is_ok() {
                continue;
            }
            let values = groups.entry(key).or_default();
            if !values.contains(&value) {
                values.push(value);
            }
        }
        for (_, domain) in groups {
            let order: Vec<_> = domain.into_iter().map(str::to_owned).collect();
            let mut sorted = order.clone();
            sorted.sort_unstable();
            self.enums
                .entry(sorted)
                .and_modify(|prior| {
                    if prior != &order {
                        prior.clear();
                    }
                })
                .or_insert(order);
        }
    }

    /// A value set seen in conflicting Java orders provides no evidence.
    /// Only contiguous, canonical integer intervals have a numeric fallback.
    pub(super) fn unknown_enum<'a>(&self, block: &str, properties: &'a Properties) -> Option<&'a str> {
        if self.declared.contains_key(block) {
            return None;
        }
        properties.iter().find_map(|(key, property)| {
            let StateProperty::Enum { values } = property else { return None };
            (!integer_order(values) && self.enums.get(values).is_none_or(Vec::is_empty))
                .then_some(key.as_str())
        })
    }

    /// Index the actual local rows by Java StateDefinition ordinal. The
    /// alphabetically first property varies slowest. Local defaults and
    /// template order are independent of that ordinal (notably booleans).
    #[cfg(test)]
    pub(crate) fn wire_ids<'a>(
        &self,
        properties: &Properties,
        first: u32,
        rows: impl Iterator<Item = &'a [(String, String)]>,
    ) -> Option<Vec<u32>> {
        self.wire_ids_for("", properties, first, rows)
    }

    pub(crate) fn wire_ids_for<'a>(
        &self,
        block: &str,
        properties: &Properties,
        first: u32,
        rows: impl Iterator<Item = &'a [(String, String)]>,
    ) -> Option<Vec<u32>> {
        if self
            .declared
            .get(block)
            .is_some_and(|d| d.len() != properties.len())
        {
            return None;
        }
        let mut order = Vec::new();
        let mut count = 1usize;
        for (key, property) in properties {
            let values = if let Some(declared) = self.declared.get(block) {
                let values = declared.get(key)?;
                let local = property.values();
                if local.len() != values.len()
                    || values.iter().collect::<BTreeSet<_>>().len() != values.len()
                    || !values.iter().all(|s| local.contains(&s.as_str()))
                {
                    return None;
                }
                values.iter().map(String::as_str).collect()
            } else {
                match property {
                    StateProperty::Boolean => vec!["true", "false"],
                    StateProperty::Enum { values } if integer_order(values) => {
                        property.values()
                    }
                    StateProperty::Enum { values } => {
                        let domain = self.enums.get(values)?;
                        if domain.is_empty() {
                            return None;
                        }
                        domain.iter().map(String::as_str).collect()
                    }
                }
            };
            count = count.checked_mul(values.len())?;
            if count == 0 || count > MAX_STATES_PER_BLOCK {
                return None;
            }
            order.push((key, values));
        }
        first.checked_add(count as u32).filter(|&end| end <= crate::mod_content::MAX_STATES)?;
        let mut ids = vec![u32::MAX; count];
        for (offset, row) in rows.enumerate() {
            if offset >= count || row.len() != order.len() {
                return None;
            }
            let mut index = 0;
            for ((name, value), (key, values)) in row.iter().zip(&order) {
                if name != *key {
                    return None;
                }
                index = index * values.len() + values.iter().position(|v| *v == value)?;
            }
            if ids[index] != u32::MAX {
                return None;
            }
            ids[index] = first.checked_add(offset as u32)?;
        }
        (!ids.contains(&u32::MAX)).then_some(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn variants(selectors: &[&str]) -> Option<(Properties, usize)> {
        let variants: BTreeMap<_, _> = selectors
            .iter()
            .map(|key| (key, json!({"model": "sample:block/test"})))
            .collect();
        infer(&serde_json::to_vec(&json!({"variants": variants})).unwrap())
    }

    fn rows(properties: &Properties) -> Vec<Vec<(String, String)>> {
        let mut rows = vec![Vec::new()];
        for (key, prop) in properties {
            rows = rows
                .into_iter()
                .flat_map(|row| {
                    prop.values().into_iter().map(move |value| {
                        let mut row = row.clone();
                        row.push((key.clone(), value.to_owned()));
                        row
                    })
                })
                .collect();
        }
        rows
    }

    #[test]
    fn hidden_properties_and_block_specific_order_survive_partial_selectors() {
        let data = br#"{"variants":{"mode=a":{"model":"x"},"mode=b":{"model":"y"}}}"#;
        let mut layout = BTreeMap::from([
            (
                "hidden".to_owned(),
                vec!["true".to_owned(), "false".to_owned()],
            ),
            ("mode".to_owned(), vec!["b".to_owned(), "a".to_owned()]),
        ]);
        let (props, n) = infer_declared(data, Some(&layout)).unwrap();
        assert_eq!(n, 4);
        let mut orders = StateOrders::default();
        orders
            .declared
            .insert("example:left".into(), layout.clone());
        layout.get_mut("mode").unwrap().reverse();
        orders
            .declared
            .insert("example:right".into(), layout.clone());
        let rows = rows(&props);
        let wire = |name| orders.wire_ids_for(name, &props, 10, rows.iter().map(Vec::as_slice));
        assert_eq!(wire("example:left"), Some(vec![13, 12, 11, 10]));
        assert_eq!(wire("example:right"), Some(vec![12, 13, 10, 11]));
        assert!(wire("unrelated:block").is_none());
        layout.remove("mode");
        assert!(infer_declared(data, Some(&layout)).is_none());
        let partial = br#"{"multipart":[{"when":{"level":"1"},"apply":{"model":"a"}}]}"#;
        let layout = BTreeMap::from([("level".to_owned(), vec!["0".into(), "1".into()])]);
        assert_eq!(infer_declared(partial, Some(&layout)).unwrap().1, 2);
    }

    #[test]
    fn single_state_weighted_choices_share_one_ordinal() {
        let (properties, n) =
            infer(br#"{"variants":{"":[{"model":"a"},{"model":"b","weight":2}]}}"#).unwrap();
        assert_eq!(n, 1);
        assert!(properties.is_empty());
        assert_eq!(
            StateOrders::default().wire_ids(
                &properties,
                17,
                rows(&properties).iter().map(Vec::as_slice)
            ),
            Some(vec![17])
        );
    }

    #[test]
    fn canonical_order_is_independent_of_json_order_local_defaults_and_property_names() {
        let (props, n) = variants(&[
            "on=false,side=east",
            "side=east,on=true",
            "side=north,on=true",
            "side=north,on=false",
            "side=south,on=true",
            "side=south,on=false",
            "side=west,on=true",
            "side=west,on=false",
        ])
        .unwrap();
        assert_eq!(n, 8);
        let mut orders = StateOrders::default();
        orders.observe(
            ["north", "north", "south", "west", "east"]
                .into_iter()
                .map(|v| ("facing", v)),
        );
        let rows = rows(&props);
        assert_eq!(
            orders.wire_ids(&props, 100, rows.iter().map(Vec::as_slice)),
            Some(vec![105, 106, 107, 104, 101, 102, 103, 100])
        );
        assert!(
            orders
                .wire_ids(&props, 100, rows[..7].iter().map(Vec::as_slice))
                .is_none()
        );
        assert!(
            orders
                .wire_ids(&props, 100, std::iter::repeat_n(rows[0].as_slice(), 8))
                .is_none()
        );
    }

    #[test]
    fn integer_values_are_numeric_and_boolean_waterlogging_keeps_its_type() {
        let (props, n) = variants(&[
            "age=10,waterlogged=true",
            "age=9,waterlogged=true",
            "age=9,waterlogged=false",
            "waterlogged=false,age=10",
        ])
        .unwrap();
        assert_eq!(n, 4);
        assert_eq!(props["age"].values(), ["9", "10"]);
        assert!(matches!(props["waterlogged"], StateProperty::Boolean));
        assert_eq!(
            StateOrders::default().wire_ids(&props, 9, rows(&props).iter().map(Vec::as_slice)),
            Some(vec![10, 9, 12, 11])
        );
    }

    #[test]
    fn partial_variants_must_cover_the_product_without_overlap() {
        let (_, count) = variants(&["lit=false", "lit=true,up=true", "up=false,lit=true"]).unwrap();
        assert_eq!(count, 4);
        assert!(variants(&["lit=false", "lit=true,up=true"]).is_none());
        assert!(variants(&["lit=false", "up=true", "up=false,lit=true"]).is_none());
    }

    #[test]
    fn multipart_collects_nested_boolean_terms_and_ignores_model_count() {
        let (props, n) = infer(
            br#"{"multipart":[
            {"apply":{"model":"demo:base"}},
            {"when":{"AND":[{"up":true},{"OR":[{"west":"!false"},{"east":"false|true"}]}]},
             "apply":[{"model":"demo:a"},{"model":"demo:b"}]}
        ]}"#,
        )
        .unwrap();
        assert_eq!(n, 8);
        assert_eq!(
            props.keys().map(String::as_str).collect::<Vec<_>>(),
            ["east", "up", "west"]
        );
    }

    #[test]
    fn unresolved_or_conflicting_enum_orders_are_not_guessed() {
        let (props, _) = variants(&["mode=fast", "mode=slow"]).unwrap();
        let mut orders = StateOrders::default();
        let wire = |orders: &StateOrders| {
            orders.wire_ids(&props, 1, rows(&props).iter().map(Vec::as_slice))
        };
        assert!(wire(&orders).is_none());
        orders.observe([("mode", "slow"), ("mode", "fast")].into_iter());
        assert_eq!(wire(&orders), Some(vec![2, 1]));
        orders.observe([("mode", "fast"), ("mode", "slow")].into_iter());
        assert!(wire(&orders).is_none());
    }

    #[test]
    fn malformed_incomplete_and_oversize_layouts_are_rejected() {
        for selectors in [
            &["a=true"][..],
            &["bad"],
            &["a=0,a=1"],
            &["a=0", "a=2"],
            &["a=01", "a=2"],
            &["a=0", "a=1,b=true"],
            &["a=true,b=true", "a=false,b=false"],
            &["a=true,b=false", "b=false,a=true"],
            &["", "b=true", "b=false"],
            &["waterlogged=0", "waterlogged=1"],
            &["k=foo/bar", "k=other"],
        ] {
            assert!(variants(selectors).is_none(), "{selectors:?}");
        }
        let selectors: Vec<_> = (0..13)
            .map(|i| {
                json!({"when":{format!("bit{i}"):true},
            "apply":{"model":"demo:block/test"}})
            })
            .collect();
        assert!(infer(&serde_json::to_vec(&json!({"multipart": selectors})).unwrap()).is_none());
        assert!(
            infer(br#"{"variants":{"":{"model":"a"}},"multipart":[{"apply":{"model":"a"}}]}"#)
                .is_none()
        );
        assert!(infer(br#"{"variants":{"":{"model":"a","y":45}}}"#).is_none());
        assert!(
            infer(br#"{"variants":{"":{"model":"a"}},"neoforge:definition_type":"a:test"}"#)
                .is_none()
        );
    }
}
