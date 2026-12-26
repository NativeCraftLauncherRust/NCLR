use crate::{baseline_rules::transform_nbt, nbt::*};
fn roundtrip(tag: Tag) -> Tag {
    let named = NamedTag { name: JavaString::default(), tag };
    let bytes = write_named(&named, Limits::default()).unwrap();
    let (out, len) = read_named(&bytes, Limits::default()).unwrap();
    assert_eq!(len, bytes.len());
    assert_eq!(out, named);
    out.tag
}

pub fn check(protocol: i32, loaded: bool) {
    let key = format!("old{protocol}");
    let other = if protocol == 777 { "old779" } else { "old777" };
    for (scope,name) in [("chunk","root"), ("world_saved_data","weather")] {
        let original = Tag::compound([
            (key.as_str(),Tag::Int(-7)), (other,Tag::Int(77)),
            ("mod:opaque",Tag::String(JavaString(vec![0xd800, 65]))),
        ]);
        let mapped = transform_nbt(scope,name,roundtrip(original.clone()),false);
        assert_eq!(mapped.get("value"),loaded.then_some(&Tag::Long(-7)));
        assert_eq!(transform_nbt(scope,name,mapped.clone(),false),mapped);
        assert_eq!(mapped.get(other),Some(&Tag::Int(77)));
        assert_eq!(transform_nbt(scope,name,roundtrip(mapped),true),original);
        assert_eq!(transform_nbt(scope,"other",original.clone(),false),original);
        let collision = Tag::compound([(key.as_str(),Tag::Int(5)),("value",Tag::Int(9))]);
        assert_eq!(transform_nbt(scope,name,collision.clone(),false),collision);
        let overflow = Tag::compound([("value",Tag::Long(i64::MAX))]);
        assert_eq!(transform_nbt(scope,name,overflow.clone(),true),overflow);
    }
}
