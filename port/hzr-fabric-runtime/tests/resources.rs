use hzr_fabric_runtime::{Entrypoints, Runtime};
use hzr_java_runtime::{
    Bindings, Classes, Lambda, Method, Value::{self, *}, VirtualFs,
};
use std::collections::BTreeMap;

fn runtime() -> Runtime {
    runtime_with_classes(Classes::default())
}

fn runtime_with_classes(classes: Classes) -> Runtime {
    let mut resources = BTreeMap::new();
    resources.insert("assets/test/data.txt".into(), b"hello".to_vec());
    resources.insert("assets/test/dir/nested.dat".into(), b"nested".to_vec());
    resources.insert(
        "pack.mcmeta".into(),
        br#"{"pack":{"description":"Test Pack","pack_format":15}}"#.to_vec(),
    );
    resources.insert(
        "data/test/tags/item/ruby.json".into(),
        br#"{"values":["test:gem"]}"#.to_vec(),
    );
    resources.insert(
        "data/test/tags/block/ruby.json".into(),
        br##"{"values":["test:gem_block","#test:nested"]}"##.to_vec(),
    );
    resources.insert(
        "data/test/tags/block/nested.json".into(),
        br#"{"values":["test:deep_block"]}"#.to_vec(),
    );
    let mut item_tags = BTreeMap::new();
    item_tags.insert(
        "test:ruby".into(),
        ["test:gem".to_string()].into_iter().collect(),
    );
    let entries = Entrypoints {
        namespace: "test".into(),
        namespaces: ["test".to_string()].into_iter().collect(),
        main: Vec::new(),
        client: Vec::new(),
    };
    Runtime::load_with_resources(
        classes,
        &entries,
        ["test".to_string()].into_iter().collect(),
        VirtualFs::default(),
        resources,
        item_tags,
        |_| {},
    )
    .unwrap()
}

fn read_all(rt: &mut Runtime, stream: Value) -> Vec<u8> {
    let bytes = rt
        .vm
        .call(
            &mut rt.host,
            stream,
            &Method::new("java/io/InputStream", "readAllBytes", "()[B"),
            &[],
        )
        .unwrap();
    rt.vm
        .obj(bytes)
        .unwrap()
        .elements
        .iter()
        .map(|v| v.int().unwrap() as u8)
        .collect()
}

#[test]
fn class_resource_stream_reads_host_resources() {
    let mut rt = runtime();
    let class = rt.vm.intern("java/lang/Class", "test/Test").unwrap();
    let name = rt.vm.string("/assets/test/data.txt").unwrap();
    let stream = rt
        .vm
        .call(
            &mut rt.host,
            class,
            &Method::new(
                "java/lang/Class",
                "getResourceAsStream",
                "(Ljava/lang/String;)Ljava/io/InputStream;",
            ),
            &[name],
        )
        .unwrap();
    assert_ne!(stream, Null);
    assert_eq!(read_all(&mut rt, stream), b"hello");
    let missing = rt.vm.string("/assets/test/missing.txt").unwrap();
    let none = rt
        .vm
        .call(
            &mut rt.host,
            class,
            &Method::new(
                "java/lang/Class",
                "getResourceAsStream",
                "(Ljava/lang/String;)Ljava/io/InputStream;",
            ),
            &[missing],
        )
        .unwrap();
    assert_eq!(none, Null);
}

#[test]
fn resource_loader_exposes_host_resources() {
    let mut rt = runtime();
    let pack_type = rt
        .host
        .get_static(
            &mut rt.vm,
            &Method::new(
                "net/minecraft/server/packs/PackType",
                "CLIENT_RESOURCES",
                "Lnet/minecraft/server/packs/PackType;",
            ),
        )
        .unwrap()
        .unwrap();
    let loader = rt
        .vm
        .call_static(
            &mut rt.host,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "get",
                "(Lnet/minecraft/server/packs/PackType;)Lnet/fabricmc/fabric/api/resource/v1/ResourceLoader;",
            ),
            &[pack_type],
        )
        .unwrap();
    let id = rt
        .vm
        .intern("net/minecraft/resources/Identifier", "test:data.txt")
        .unwrap();
    let opt = rt
        .vm
        .call(
            &mut rt.host,
            loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "getResource",
                "(Lnet/minecraft/resources/Identifier;)Ljava/util/Optional;",
            ),
            &[id],
        )
        .unwrap();
    let resource = rt.vm.obj(opt).unwrap().get("#some").unwrap();
    let stream = rt
        .vm
        .call(
            &mut rt.host,
            resource,
            &Method::new(
                "net/minecraft/server/packs/resources/Resource",
                "open",
                "()Ljava/io/InputStream;",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(read_all(&mut rt, stream), b"hello");
    let location = rt
        .vm
        .call(
            &mut rt.host,
            resource,
            &Method::new(
                "net/minecraft/server/packs/resources/Resource",
                "getLocation",
                "()Lnet/minecraft/resources/Identifier;",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(rt.vm.text(location).unwrap(), "test:data.txt");
    let stream2 = rt
        .vm
        .call(
            &mut rt.host,
            loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "getResourceAsStream",
                "(Lnet/minecraft/resources/Identifier;)Ljava/io/InputStream;",
            ),
            &[id],
        )
        .unwrap();
    assert_eq!(read_all(&mut rt, stream2), b"hello");
    let stack = rt
        .vm
        .call(
            &mut rt.host,
            loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "getResourceStack",
                "(Lnet/minecraft/resources/Identifier;)Ljava/util/List;",
            ),
            &[id],
        )
        .unwrap();
    assert_eq!(rt.vm.obj(stack).unwrap().elements.len(), 1);
    let ns_arg = rt.vm.string("test").unwrap();
    let path_arg = rt.vm.string("").unwrap();
    let type_arg = rt.vm.string(".txt").unwrap();
    let listed = rt
        .vm
        .call(
            &mut rt.host,
            loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "listResources",
                "(Ljava/lang/String;Ljava/lang/String;Lnet/fabricmc/fabric/api/resource/v1/ResourceType;)Ljava/util/stream/Stream;",
            ),
            &[ns_arg, path_arg, type_arg],
        )
        .unwrap();
    let ids = rt.vm.obj(listed).unwrap().elements.clone();
    assert_eq!(ids.len(), 1);
    assert_eq!(rt.vm.text(ids[0]).unwrap(), "test:data");
    let all = rt
        .vm
        .call(
            &mut rt.host,
            loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "getAllResources",
                "(Lnet/minecraft/resources/Identifier;)Ljava/util/List;",
            ),
            &[id],
        )
        .unwrap();
    assert_eq!(rt.vm.obj(all).unwrap().elements.len(), 1);
    let thrown = rt
        .vm
        .call(
            &mut rt.host,
            loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "getResourceOrThrow",
                "(Lnet/minecraft/resources/Identifier;)Lnet/minecraft/server/packs/resources/Resource;",
            ),
            &[id],
        )
        .unwrap();
    assert_ne!(thrown, Null);
    let missing = rt
        .vm
        .intern("net/minecraft/resources/Identifier", "test:missing.txt")
        .unwrap();
    let empty = rt
        .vm
        .call(
            &mut rt.host,
            loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "getResource",
                "(Lnet/minecraft/resources/Identifier;)Ljava/util/Optional;",
            ),
            &[missing],
        )
        .unwrap();
    assert!(rt.vm.obj(empty).unwrap().get("#some").is_none());
    assert!(
        rt.vm
            .call(
                &mut rt.host,
                loader,
                &Method::new(
                    "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                    "getResourceOrThrow",
                    "(Lnet/minecraft/resources/Identifier;)Lnet/minecraft/server/packs/resources/Resource;",
                ),
                &[missing],
            )
            .is_err()
    );
    let missing_stream = rt
        .vm
        .call(
            &mut rt.host,
            loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "getResourceAsStream",
                "(Lnet/minecraft/resources/Identifier;)Ljava/io/InputStream;",
            ),
            &[missing],
        )
        .unwrap();
    assert_eq!(missing_stream, Null);
    rt.vm
        .call(
            &mut rt.host,
            loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "registerReloadListener",
                "(Lnet/minecraft/resources/Identifier;Lnet/minecraft/server/packs/resources/PreparableReloadListener;)V",
            ),
            &[id, Null],
        )
        .unwrap();
    let server_type = rt
        .host
        .get_static(
            &mut rt.vm,
            &Method::new(
                "net/minecraft/server/packs/PackType",
                "SERVER_DATA",
                "Lnet/minecraft/server/packs/PackType;",
            ),
        )
        .unwrap()
        .unwrap();
    let server_loader = rt
        .vm
        .call_static(
            &mut rt.host,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "get",
                "(Lnet/minecraft/server/packs/PackType;)Lnet/fabricmc/fabric/api/resource/v1/ResourceLoader;",
            ),
            &[server_type],
        )
        .unwrap();
    let tag_id = rt
        .vm
        .intern(
            "net/minecraft/resources/Identifier",
            "test:tags/item/ruby.json",
        )
        .unwrap();
    let tag_opt = rt
        .vm
        .call(
            &mut rt.host,
            server_loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "getResource",
                "(Lnet/minecraft/resources/Identifier;)Ljava/util/Optional;",
            ),
            &[tag_id],
        )
        .unwrap();
    assert!(rt.vm.obj(tag_opt).unwrap().get("#some").is_some());
    let tag_ns = rt.vm.string("test").unwrap();
    let tag_path = rt.vm.string("tags/item").unwrap();
    let tag_suffix = rt.vm.string(".json").unwrap();
    let tag_list = rt
        .vm
        .call(
            &mut rt.host,
            server_loader,
            &Method::new(
                "net/fabricmc/fabric/api/resource/v1/ResourceLoader",
                "listResources",
                "(Ljava/lang/String;Ljava/lang/String;Lnet/fabricmc/fabric/api/resource/v1/ResourceType;)Ljava/util/stream/Stream;",
            ),
            &[tag_ns, tag_path, tag_suffix],
        )
        .unwrap();
    let tag_ids = rt.vm.obj(tag_list).unwrap().elements.clone();
    assert_eq!(tag_ids.len(), 1);
    assert_eq!(rt.vm.text(tag_ids[0]).unwrap(), "test:tags/item/ruby");
}

#[test]
fn item_stack_checks_host_item_tags() {
    let mut rt = runtime();
    let item = rt
        .vm
        .intern("net/minecraft/world/item/Item", "test:gem")
        .unwrap();
    let stack = rt
        .vm
        .alloc("net/minecraft/world/item/ItemStack")
        .unwrap();
    rt.vm
        .call(
            &mut rt.host,
            stack,
            &Method::new(
                "net/minecraft/world/item/ItemStack",
                "<init>",
                "(Lnet/minecraft/core/Holder;)V",
            ),
            &[item],
        )
        .unwrap();
    let tag = rt.vm.alloc("net/minecraft/tags/TagKey").unwrap();
    let tag_id = rt
        .vm
        .intern("net/minecraft/resources/Identifier", "test:ruby")
        .unwrap();
    rt.vm.set(tag, "#id", tag_id).unwrap();
    rt.vm.set(tag, "#registry", Null).unwrap();
    let matched = rt
        .vm
        .call(
            &mut rt.host,
            stack,
            &Method::new(
                "net/minecraft/world/item/ItemStack",
                "is",
                "(Lnet/minecraft/tags/TagKey;)Z",
            ),
            &[tag],
        )
        .unwrap();
    assert_eq!(matched, I(1));
    let other = rt.vm.alloc("net/minecraft/tags/TagKey").unwrap();
    let other_id = rt
        .vm
        .intern("net/minecraft/resources/Identifier", "test:other")
        .unwrap();
    rt.vm.set(other, "#id", other_id).unwrap();
    rt.vm.set(other, "#registry", Null).unwrap();
    let unmatched = rt
        .vm
        .call(
            &mut rt.host,
            stack,
            &Method::new(
                "net/minecraft/world/item/ItemStack",
                "is",
                "(Lnet/minecraft/tags/TagKey;)Z",
            ),
            &[other],
        )
        .unwrap();
    assert_eq!(unmatched, I(0));
}

#[test]
fn flammable_registry_tracks_entries() {
    let mut rt = runtime();
    let registry = rt
        .vm
        .call_static(
            &mut rt.host,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry",
                "getDefaultInstance",
                "()Lnet/fabricmc/fabric/api/registry/FlammableBlockRegistry;",
            ),
            &[],
        )
        .unwrap();
    let block = rt
        .vm
        .intern("net/minecraft/world/level/block/Block", "test:block")
        .unwrap();
    rt.vm
        .call(
            &mut rt.host,
            registry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry",
                "add",
                "(Lnet/minecraft/world/level/block/Block;II)V",
            ),
            &[block, I(5), I(10)],
        )
        .unwrap();
    let contains = rt
        .vm
        .call(
            &mut rt.host,
            registry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry",
                "contains",
                "(Lnet/minecraft/world/level/block/Block;)Z",
            ),
            &[block],
        )
        .unwrap();
    assert_eq!(contains, I(1));
    let entry = rt
        .vm
        .call(
            &mut rt.host,
            registry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry",
                "get",
                "(Lnet/minecraft/world/level/block/Block;)Lnet/fabricmc/fabric/api/registry/FlammableBlockRegistry$Entry;",
            ),
            &[block],
        )
        .unwrap();
    let burn = rt
        .vm
        .call(
            &mut rt.host,
            entry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry$Entry",
                "getBurnChance",
                "()I",
            ),
            &[],
        )
        .unwrap();
    let spread = rt
        .vm
        .call(
            &mut rt.host,
            entry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry$Entry",
                "getSpreadChance",
                "()I",
            ),
            &[],
        )
        .unwrap();
    assert_eq!((burn, spread), (I(5), I(10)));
    rt.vm
        .call(
            &mut rt.host,
            registry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry",
                "remove",
                "(Lnet/minecraft/world/level/block/Block;)V",
            ),
            &[block],
        )
        .unwrap();
    let contains = rt
        .vm
        .call(
            &mut rt.host,
            registry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry",
                "contains",
                "(Lnet/minecraft/world/level/block/Block;)Z",
            ),
            &[block],
        )
        .unwrap();
    assert_eq!(contains, I(0));
    let tag = rt.vm.alloc("net/minecraft/tags/TagKey").unwrap();
    let tag_id = rt
        .vm
        .intern("net/minecraft/resources/Identifier", "test:flammable")
        .unwrap();
    rt.vm.set(tag, "#id", tag_id).unwrap();
    rt.vm.set(tag, "#registry", Null).unwrap();
    let tagged_block = rt
        .vm
        .alloc("net/minecraft/world/level/block/Block")
        .unwrap();
    let tagged_id = rt
        .vm
        .intern("net/minecraft/resources/Identifier", "test:tagged_block")
        .unwrap();
    rt.vm.set(tagged_block, "#id", tagged_id).unwrap();
    let tags = rt.vm.sequence("java/util/List", &[tag]).unwrap();
    rt.vm.set(tagged_block, "#tags", tags).unwrap();
    rt.vm
        .call(
            &mut rt.host,
            registry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry",
                "add",
                "(Lnet/minecraft/tags/TagKey;II)V",
            ),
            &[tag, I(3), I(7)],
        )
        .unwrap();
    let tagged_entry = rt
        .vm
        .call(
            &mut rt.host,
            registry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry",
                "get",
                "(Lnet/minecraft/world/level/block/Block;)Lnet/fabricmc/fabric/api/registry/FlammableBlockRegistry$Entry;",
            ),
            &[tagged_block],
        )
        .unwrap();
    assert_ne!(tagged_entry, Null);
    let tagged_burn = rt
        .vm
        .call(
            &mut rt.host,
            tagged_entry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry$Entry",
                "getBurnChance",
                "()I",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(tagged_burn, I(3));
    rt.vm
        .call(
            &mut rt.host,
            registry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry",
                "remove",
                "(Lnet/minecraft/tags/TagKey;)V",
            ),
            &[tag],
        )
        .unwrap();
    let tagged_contains = rt
        .vm
        .call(
            &mut rt.host,
            registry,
            &Method::new(
                "net/fabricmc/fabric/api/registry/FlammableBlockRegistry",
                "contains",
                "(Lnet/minecraft/world/level/block/Block;)Z",
            ),
            &[tagged_block],
        )
        .unwrap();
    assert_eq!(tagged_contains, I(0));
    let heightmap = rt
        .vm
        .intern("net/minecraft/world/level/levelgen/Heightmap$Types", "WORLD_SURFACE")
        .unwrap();
    let opaque = rt
        .vm
        .call(
            &mut rt.host,
            heightmap,
            &Method::new(
                "net/minecraft/world/level/levelgen/Heightmap$Types",
                "isOpaque",
                "()Z",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(opaque, I(0));
}

#[test]
fn empty_and_full_item_fluid_storages_transfer() {
    let mut rt = runtime();
    let water = rt
        .vm
        .intern("net/minecraft/world/level/material/Fluid", "minecraft:water")
        .unwrap();
    let variant = rt
        .vm
        .call_static(
            &mut rt.host,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant",
                "of",
                "(Lnet/minecraft/world/level/material/Fluid;)Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
            ),
            &[water],
        )
        .unwrap();
    let item = rt
        .vm
        .intern("net/minecraft/world/item/Item", "minecraft:bucket")
        .unwrap();
    let empty = rt
        .vm
        .alloc("net/fabricmc/fabric/api/transfer/v1/fluid/base/EmptyItemFluidStorage")
        .unwrap();
    rt.vm
        .call(
            &mut rt.host,
            empty,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/EmptyItemFluidStorage",
                "<init>",
                "(Lnet/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext;Lnet/minecraft/world/item/Item;Lnet/minecraft/world/level/material/Fluid;J)V",
            ),
            &[Null, item, water, J(1000)],
        )
        .unwrap();
    let inserted = rt
        .vm
        .call(
            &mut rt.host,
            empty,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/EmptyItemFluidStorage",
                "insert",
                "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;JLnet/fabricmc/fabric/api/transfer/v1/transaction/TransactionContext;)J",
            ),
            &[variant, J(1000), Null],
        )
        .unwrap();
    assert_eq!(inserted, J(1000));
    let extracted = rt
        .vm
        .call(
            &mut rt.host,
            empty,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/EmptyItemFluidStorage",
                "extract",
                "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;JLnet/fabricmc/fabric/api/transfer/v1/transaction/TransactionContext;)J",
            ),
            &[variant, J(100), Null],
        )
        .unwrap();
    assert_eq!(extracted, J(0));
    let amount = rt
        .vm
        .call(
            &mut rt.host,
            empty,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/EmptyItemFluidStorage",
                "getAmount",
                "()J",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(amount, J(1000));
    let empty_resource = rt
        .vm
        .call(
            &mut rt.host,
            empty,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/EmptyItemFluidStorage",
                "getResource",
                "()Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(rt.vm.text(empty_resource).unwrap(), "minecraft:water");
    let empty_capacity = rt
        .vm
        .call(
            &mut rt.host,
            empty,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/EmptyItemFluidStorage",
                "getCapacity",
                "()J",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(empty_capacity, J(1000));
    let empty_blank = rt
        .vm
        .call(
            &mut rt.host,
            empty,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/EmptyItemFluidStorage",
                "isResourceBlank",
                "()Z",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(empty_blank, I(0));

    let full = rt
        .vm
        .alloc("net/fabricmc/fabric/api/transfer/v1/fluid/base/FullItemFluidStorage")
        .unwrap();
    rt.vm
        .call(
            &mut rt.host,
            full,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/FullItemFluidStorage",
                "<init>",
                "(Lnet/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext;Lnet/minecraft/world/item/Item;Lnet/minecraft/world/level/material/Fluid;J)V",
            ),
            &[Null, item, water, J(1000)],
        )
        .unwrap();
    let extracted = rt
        .vm
        .call(
            &mut rt.host,
            full,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/FullItemFluidStorage",
                "extract",
                "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;JLnet/fabricmc/fabric/api/transfer/v1/transaction/TransactionContext;)J",
            ),
            &[variant, J(400), Null],
        )
        .unwrap();
    assert_eq!(extracted, J(400));
    let amount = rt
        .vm
        .call(
            &mut rt.host,
            full,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/FullItemFluidStorage",
                "getAmount",
                "()J",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(amount, J(600));
    let inserted = rt
        .vm
        .call(
            &mut rt.host,
            full,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/FullItemFluidStorage",
                "insert",
                "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;JLnet/fabricmc/fabric/api/transfer/v1/transaction/TransactionContext;)J",
            ),
            &[variant, J(100), Null],
        )
        .unwrap();
    assert_eq!(inserted, J(0));
    let full_resource = rt
        .vm
        .call(
            &mut rt.host,
            full,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/FullItemFluidStorage",
                "getResource",
                "()Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(rt.vm.text(full_resource).unwrap(), "minecraft:water");
    let full_capacity = rt
        .vm
        .call(
            &mut rt.host,
            full,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/FullItemFluidStorage",
                "getCapacity",
                "()J",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(full_capacity, J(1000));
    let full_blank = rt
        .vm
        .call(
            &mut rt.host,
            full,
            &Method::new(
                "net/fabricmc/fabric/api/transfer/v1/fluid/base/FullItemFluidStorage",
                "isResourceBlank",
                "()Z",
            ),
            &[],
        )
        .unwrap();
    assert_eq!(full_blank, I(0));
}

#[test]
fn advancement_progress_first_date_and_recipe_codecs() {
    let mut rt = runtime();
    let progress = rt
        .vm
        .alloc("net/minecraft/advancements/AdvancementProgress")
        .unwrap();
    rt.vm
        .call(
            &mut rt.host,
            progress,
            &Method::new(
                "net/minecraft/advancements/AdvancementProgress",
                "<init>",
                "()V",
            ),
            &[],
        )
        .unwrap();
    let requirements = rt
        .vm
        .alloc("net/minecraft/advancements/AdvancementRequirements")
        .unwrap();
    let crit = rt.vm.string("crit").unwrap();
    let group = rt.vm.sequence("java/util/List", &[crit]).unwrap();
    let groups = rt.vm.sequence("java/util/List", &[group]).unwrap();
    rt.vm.set(requirements, "#requirements", groups).unwrap();
    rt.vm
        .call(
            &mut rt.host,
            progress,
            &Method::new(
                "net/minecraft/advancements/AdvancementProgress",
                "update",
                "(Lnet/minecraft/advancements/AdvancementRequirements;)V",
            ),
            &[requirements],
        )
        .unwrap();
    let granted = rt
        .vm
        .call(
            &mut rt.host,
            progress,
            &Method::new(
                "net/minecraft/advancements/AdvancementProgress",
                "grantProgress",
                "(Ljava/lang/String;)Z",
            ),
            &[crit],
        )
        .unwrap();
    assert_eq!(granted, I(1));
    let first = rt
        .vm
        .call(
            &mut rt.host,
            progress,
            &Method::new(
                "net/minecraft/advancements/AdvancementProgress",
                "getFirstProgressDate",
                "()Ljava/util/Optional;",
            ),
            &[],
        )
        .unwrap();
    let instant = rt.vm.obj(first).unwrap().get("#some").unwrap();
    assert_ne!(instant, Null);
    assert!(rt.vm.obj(instant).unwrap().get("#seconds").is_some());
    let empty_progress = rt
        .vm
        .alloc("net/minecraft/advancements/AdvancementProgress")
        .unwrap();
    rt.vm
        .call(
            &mut rt.host,
            empty_progress,
            &Method::new(
                "net/minecraft/advancements/AdvancementProgress",
                "<init>",
                "()V",
            ),
            &[],
        )
        .unwrap();
    let empty_first = rt
        .vm
        .call(
            &mut rt.host,
            empty_progress,
            &Method::new(
                "net/minecraft/advancements/AdvancementProgress",
                "getFirstProgressDate",
                "()Ljava/util/Optional;",
            ),
            &[],
        )
        .unwrap();
    assert!(rt.vm.obj(empty_first).unwrap().get("#some").is_none());

    let codec = rt
        .host
        .get_static(
            &mut rt.vm,
            &Method::new(
                "net/minecraft/world/item/crafting/Recipe",
                "CODEC",
                "Lcom/mojang/serialization/Codec;",
            ),
        )
        .unwrap()
        .unwrap();
    assert_ne!(codec, Null);
    let stream_codec = rt
        .host
        .get_static(
            &mut rt.vm,
            &Method::new(
                "net/minecraft/world/item/crafting/Recipe",
                "STREAM_CODEC",
                "Lnet/minecraft/network/codec/StreamCodec;",
            ),
        )
        .unwrap()
        .unwrap();
    assert_ne!(stream_codec, Null);
    let conditional = rt
        .host
        .get_static(
            &mut rt.vm,
            &Method::new(
                "net/minecraft/world/item/crafting/Recipe",
                "CONDITIONAL_CODEC",
                "Lcom/mojang/serialization/Codec;",
            ),
        )
        .unwrap()
        .unwrap();
    assert_ne!(conditional, Null);
}

#[test]
fn resource_metadata_structured_sections_and_pack_metadata() {
    let mut rt = runtime();
    let json = br#"{"pack":{"description":{"text":"Structured"},"pack_format":15,"supported_formats":{"min_inclusive":15,"max_inclusive":21}},"custom":{"x":1,"flag":true,"list":["a",2]}}"#;
    let stream = byte_stream(&mut rt, json);
    let metadata = call_static(
        &mut rt,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "fromJsonStream",
        "(Ljava/io/InputStream;)Lnet/minecraft/server/packs/resources/ResourceMetadata;",
        &[stream],
    );
    let pack_type = static_field(
        &mut rt,
        "net/minecraft/server/packs/metadata/MetadataSectionType",
        "PACK",
        "Lnet/minecraft/server/packs/metadata/MetadataSectionType;",
    );
    let pack_opt = call_method(
        &mut rt,
        metadata,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "getSection",
        "(Lnet/minecraft/server/packs/metadata/MetadataSectionType;)Ljava/util/Optional;",
        &[pack_type],
    );
    let pack = rt.vm.obj(pack_opt).unwrap().get("#some").unwrap();
    let description = call_method(
        &mut rt,
        pack,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "description",
        "()Lnet/minecraft/network/chat/Component;",
        &[],
    );
    let description_text = call_method(
        &mut rt,
        description,
        "net/minecraft/network/chat/Component",
        "getString",
        "()Ljava/lang/String;",
        &[],
    );
    assert_eq!(rt.vm.text(description_text).unwrap(), "Structured");
    let supported = call_method(
        &mut rt,
        pack,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "supportedFormats",
        "()Ljava/util/Optional;",
        &[],
    );
    let range = rt.vm.obj(supported).unwrap().get("#some").unwrap();
    assert_eq!(rt.vm.obj(range).unwrap().get("#minInclusive"), Some(I(15)));
    assert_eq!(rt.vm.obj(range).unwrap().get("#maxInclusive"), Some(I(21)));

    let pack_section_type = static_field(
        &mut rt,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "TYPE",
        "Lnet/minecraft/server/packs/metadata/MetadataSectionType;",
    );
    let pack_section_name = call_method(
        &mut rt,
        pack_section_type,
        "net/minecraft/server/packs/metadata/MetadataSectionType",
        "getName",
        "()Ljava/lang/String;",
        &[],
    );
    assert_eq!(rt.vm.text(pack_section_name).unwrap(), "pack");
    let pack_codec = static_field(
        &mut rt,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "CODEC",
        "Lcom/mojang/serialization/Codec;",
    );
    assert_ne!(pack_codec, Null);

    let custom_type = rt
        .vm
        .alloc("net/minecraft/server/packs/metadata/MetadataSectionType")
        .unwrap();
    let custom_name = text_value(&mut rt, "custom");
    call_method(
        &mut rt,
        custom_type,
        "net/minecraft/server/packs/metadata/MetadataSectionType",
        "<init>",
        "(Ljava/lang/String;Lcom/mojang/serialization/Codec;)V",
        &[custom_name, Null],
    );
    let custom_opt = call_method(
        &mut rt,
        metadata,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "getSection",
        "(Lnet/minecraft/server/packs/metadata/MetadataSectionType;)Ljava/util/Optional;",
        &[custom_type],
    );
    let custom = rt.vm.obj(custom_opt).unwrap().get("#some").unwrap();
    assert_eq!(rt.vm.kind(custom).unwrap(), "java/util/LinkedHashMap");
    let x_key = text_value(&mut rt, "x");
    let x = call_method(
        &mut rt,
        custom,
        "java/util/LinkedHashMap",
        "get",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[x_key],
    );
    assert_eq!(rt.vm.obj(x).unwrap().get("#value"), Some(I(1)));
    let flag_key = text_value(&mut rt, "flag");
    let flag = call_method(
        &mut rt,
        custom,
        "java/util/LinkedHashMap",
        "get",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[flag_key],
    );
    assert_eq!(rt.vm.obj(flag).unwrap().get("#value"), Some(I(1)));
    let list_key = text_value(&mut rt, "list");
    let list = call_method(
        &mut rt,
        custom,
        "java/util/LinkedHashMap",
        "get",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[list_key],
    );
    let items = rt.vm.obj(list).unwrap().elements.clone();
    assert_eq!(items.len(), 2);
    assert_eq!(rt.vm.text(items[0]).unwrap(), "a");
    assert_eq!(rt.vm.obj(items[1]).unwrap().get("#value"), Some(I(2)));

    let built = rt
        .vm
        .alloc("net/minecraft/server/packs/metadata/pack/PackMetadataSection")
        .unwrap();
    let built_component = rt
        .vm
        .named("net/minecraft/network/chat/Component", "Built")
        .unwrap();
    let built_supported = rt.vm.alloc("java/util/Optional").unwrap();
    call_method(
        &mut rt,
        built,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "<init>",
        "(Lnet/minecraft/network/chat/Component;ILjava/util/Optional;)V",
        &[built_component, I(22), built_supported],
    );
    let built_format = call_method(
        &mut rt,
        built,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "packFormat",
        "()I",
        &[],
    );
    assert_eq!(built_format, I(22));
    let built_formats = call_method(
        &mut rt,
        built,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "supportedFormats",
        "()Ljava/util/Optional;",
        &[],
    );
    assert!(rt.vm.obj(built_formats).unwrap().get("#some").is_none());
}

#[test]
fn container_item_context_and_creative_fluid_interaction() {
    let mut rt = runtime();
    let water = rt
        .vm
        .intern("net/minecraft/world/level/material/Fluid", "minecraft:water")
        .unwrap();
    let water_variant = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant",
        "of",
        "(Lnet/minecraft/world/level/material/Fluid;)Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
        &[water],
    );
    let blank = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant",
        "blank",
        "()Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
        &[],
    );
    let block_storage = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "withFixedCapacity",
        "(JLjava/lang/Runnable;)Lnet/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage;",
        &[J(1000), Null],
    );
    call_method(
        &mut rt,
        block_storage,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "insert",
        "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;JLnet/fabricmc/fabric/api/transfer/v1/transaction/TransactionContext;)J",
        &[water_variant, J(300), Null],
    );
    let stack = rt.vm.alloc("net/minecraft/world/item/ItemStack").unwrap();
    rt.vm.set(stack, "#variant", blank).unwrap();
    rt.vm.set(stack, "#amount", J(0)).unwrap();
    rt.vm.set(stack, "#capacity", J(1000)).unwrap();
    let inventory = rt
        .vm
        .alloc("net/minecraft/world/entity/player/Inventory")
        .unwrap();
    rt.vm.set(inventory, "selected", I(0)).unwrap();
    let items = rt.vm.sequence("java/util/List", &[stack]).unwrap();
    rt.vm.set(inventory, "#items", items).unwrap();
    let player = rt
        .vm
        .alloc("net/minecraft/world/entity/player/Player")
        .unwrap();
    rt.vm.set(player, "inventory", inventory).unwrap();
    rt.vm.set(player, "#creative", I(1)).unwrap();
    let hand = rt
        .vm
        .intern("net/minecraft/world/InteractionHand", "MAIN_HAND")
        .unwrap();
    let moved = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/FluidStorageUtil",
        "interactWithFluidStorage",
        "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidStorage;Lnet/minecraft/world/entity/player/Player;Lnet/minecraft/world/InteractionHand;)Z",
        &[block_storage, player, hand],
    );
    assert_eq!(moved, I(1));
    assert_eq!(rt.vm.obj(stack).unwrap().get("#amount"), Some(J(0)));
    let items = rt.vm.obj(inventory).unwrap().get("#items").unwrap();
    let entries = rt.vm.obj(items).unwrap().elements.clone();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0], stack);
    assert_eq!(rt.vm.obj(entries[1]).unwrap().get("#amount"), Some(J(300)));
    assert_eq!(
        rt.vm
            .text(rt.vm.obj(entries[1]).unwrap().get("#variant").unwrap())
            .unwrap(),
        "minecraft:water"
    );

    let context = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext",
        "withConstant",
        "(Lnet/minecraft/world/item/ItemStack;)Lnet/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext;",
        &[stack],
    );
    let variant = call_method(
        &mut rt,
        context,
        "net/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext",
        "getItemVariant",
        "()Lnet/fabricmc/fabric/api/transfer/v1/context/ItemVariant;",
        &[],
    );
    assert_eq!(variant, stack);
    let amount = call_method(
        &mut rt,
        context,
        "net/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext",
        "getAmount",
        "()J",
        &[],
    );
    assert_eq!(amount, J(1));
    let with_player = call_method(
        &mut rt,
        context,
        "net/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext",
        "withPlayer",
        "(Lnet/minecraft/world/entity/player/Player;Lnet/minecraft/world/InteractionHand;)Lnet/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext;",
        &[player, hand],
    );
    assert_eq!(rt.vm.obj(with_player).unwrap().get("#player"), Some(player));
    let with_inner = call_method(
        &mut rt,
        context,
        "net/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext",
        "withInner",
        "(Lnet/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext;)Lnet/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext;",
        &[with_player],
    );
    assert_eq!(rt.vm.obj(with_inner).unwrap().get("#inner"), Some(with_player));
}

#[test]
fn recipe_manager_stores_and_queries_recipes() {
    let mut rt = runtime();
    let gem = rt
        .vm
        .intern("net/minecraft/world/item/Item", "test:gem")
        .unwrap();
    let gem_stack = rt.vm.alloc("net/minecraft/world/item/ItemStack").unwrap();
    rt.vm.set(gem_stack, "#item", gem).unwrap();
    rt.vm.set(gem_stack, "#count", I(1)).unwrap();
    let ingredient = call_static(
        &mut rt,
        "net/minecraft/world/item/crafting/Ingredient",
        "of",
        "(Lnet/minecraft/world/item/Item;)Lnet/minecraft/world/item/crafting/Ingredient;",
        &[gem],
    );
    let recipe_type = rt
        .vm
        .intern("net/minecraft/world/item/crafting/RecipeType", "test:type")
        .unwrap();
    let recipe = rt
        .vm
        .alloc("net/minecraft/world/item/crafting/Recipe")
        .unwrap();
    let ingredients = rt.vm.sequence("java/util/List", &[ingredient]).unwrap();
    rt.vm.set(recipe, "#ingredients", ingredients).unwrap();
    rt.vm.set(recipe, "#result", gem_stack).unwrap();
    rt.vm.set(recipe, "#type", recipe_type).unwrap();
    let recipe_id = ident(&mut rt, "test:recipe");
    rt.vm.set(recipe, "#id", recipe_id).unwrap();
    let input = rt
        .vm
        .alloc("net/minecraft/world/item/crafting/CraftingInput")
        .unwrap();
    let input_items = rt.vm.sequence("java/util/List", &[gem_stack]).unwrap();
    rt.vm.set(input, "#items", input_items).unwrap();
    let manager = rt
        .vm
        .alloc("net/minecraft/world/item/crafting/RecipeManager")
        .unwrap();
    let recipes = rt.vm.sequence("java/util/List", &[recipe]).unwrap();
    call_method(
        &mut rt,
        manager,
        "net/minecraft/world/item/crafting/RecipeManager",
        "replaceRecipes",
        "(Ljava/lang/Iterable;)V",
        &[recipes],
    );
    let found = call_method(
        &mut rt,
        manager,
        "net/minecraft/world/item/crafting/RecipeManager",
        "getRecipeFor",
        "(Lnet/minecraft/world/item/crafting/RecipeType;Lnet/minecraft/world/item/crafting/RecipeInput;Lnet/minecraft/world/level/Level;)Ljava/util/Optional;",
        &[recipe_type, input, Null],
    );
    let holder = rt.vm.obj(found).unwrap().get("#some").unwrap();
    let holder_id = call_method(
        &mut rt,
        holder,
        "net/minecraft/world/item/crafting/RecipeHolder",
        "id",
        "()Lnet/minecraft/resources/Identifier;",
        &[],
    );
    assert_eq!(holder_id, recipe_id);
    let holder_value = call_method(
        &mut rt,
        holder,
        "net/minecraft/world/item/crafting/RecipeHolder",
        "value",
        "()Lnet/minecraft/world/item/crafting/Recipe;",
        &[],
    );
    assert_eq!(holder_value, recipe);
    let all = call_method(
        &mut rt,
        manager,
        "net/minecraft/world/item/crafting/RecipeManager",
        "getAllRecipesFor",
        "(Lnet/minecraft/world/item/crafting/RecipeType;)Ljava/util/List;",
        &[recipe_type],
    );
    assert_eq!(rt.vm.obj(all).unwrap().elements, vec![holder]);
    let matches = call_method(
        &mut rt,
        manager,
        "net/minecraft/world/item/crafting/RecipeManager",
        "getAllMatches",
        "(Lnet/minecraft/world/item/crafting/RecipeType;Lnet/minecraft/world/item/crafting/RecipeInput;Lnet/minecraft/world/level/Level;)Ljava/util/stream/Stream;",
        &[recipe_type, input, Null],
    );
    assert_eq!(rt.vm.obj(matches).unwrap().elements, vec![holder]);
    let fabric_manager = rt
        .vm
        .alloc("net/fabricmc/fabric/api/recipe/v1/FabricRecipeManager")
        .unwrap();
    let stream = call_method(
        &mut rt,
        fabric_manager,
        "net/fabricmc/fabric/api/recipe/v1/FabricRecipeManager",
        "getRecipes",
        "()Ljava/util/stream/Stream;",
        &[],
    );
    assert_eq!(rt.vm.obj(stream).unwrap().elements, vec![holder]);
    let ordered = call_method(
        &mut rt,
        fabric_manager,
        "net/fabricmc/fabric/api/recipe/v1/FabricRecipeManager",
        "getOrderedRecipes",
        "()Ljava/util/stream/Stream;",
        &[],
    );
    assert_eq!(rt.vm.obj(ordered).unwrap().elements, vec![holder]);
    let by_type = call_method(
        &mut rt,
        fabric_manager,
        "net/fabricmc/fabric/api/recipe/v1/FabricRecipeManager",
        "byType",
        "(Lnet/minecraft/world/item/crafting/RecipeType;)Ljava/util/Map;",
        &[recipe_type],
    );
    let map = rt.vm.obj(by_type).unwrap().elements.clone();
    assert_eq!(map.len(), 2);
    assert_eq!(map[0], recipe_type);
    assert_eq!(rt.vm.obj(map[1]).unwrap().elements, vec![holder]);
    let recipe_map = call_method(
        &mut rt,
        fabric_manager,
        "net/fabricmc/fabric/api/recipe/v1/FabricRecipeManager",
        "recipeMap",
        "()Ljava/util/Map;",
        &[],
    );
    let map = rt.vm.obj(recipe_map).unwrap().elements.clone();
    assert_eq!(map.len(), 2);
    assert_eq!(map[0], recipe_id);
    assert_eq!(map[1], holder);
}

#[test]
fn resource_metadata_executes_custom_section_codecs() {
    let mut rt = runtime();
    let json = br#"{"number":42,"text":"hello","list":["a","b"],"obj":{"x":7}}"#;
    let stream = byte_stream(&mut rt, json);
    let metadata = call_static(
        &mut rt,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "fromJsonStream",
        "(Ljava/io/InputStream;)Lnet/minecraft/server/packs/resources/ResourceMetadata;",
        &[stream],
    );
    let string_codec = static_field(
        &mut rt,
        "com/mojang/serialization/Codec",
        "STRING",
        "Lcom/mojang/serialization/codecs/PrimitiveCodec;",
    );
    let int_codec = static_field(
        &mut rt,
        "com/mojang/serialization/Codec",
        "INT",
        "Lcom/mojang/serialization/codecs/PrimitiveCodec;",
    );
    let custom_type = |rt: &mut Runtime, name: &str, codec: Value| {
        let section_type = rt
            .vm
            .alloc("net/minecraft/server/packs/metadata/MetadataSectionType")
            .unwrap();
        let name = rt.vm.string(name).unwrap();
        call_method(
            rt,
            section_type,
            "net/minecraft/server/packs/metadata/MetadataSectionType",
            "<init>",
            "(Ljava/lang/String;Lcom/mojang/serialization/Codec;)V",
            &[name, codec],
        );
        section_type
    };
    let get_section = |rt: &mut Runtime, section_type: Value| {
        let opt = call_method(
            rt,
            metadata,
            "net/minecraft/server/packs/resources/ResourceMetadata",
            "getSection",
            "(Lnet/minecraft/server/packs/metadata/MetadataSectionType;)Ljava/util/Optional;",
            &[section_type],
        );
        rt.vm.obj(opt).unwrap().get("#some")
    };

    let int_type = custom_type(&mut rt, "number", int_codec);
    let number = get_section(&mut rt, int_type).unwrap();
    assert_eq!(rt.vm.obj(number).unwrap().get("#value"), Some(I(42)));

    let wrong_type = custom_type(&mut rt, "number", string_codec);
    assert!(get_section(&mut rt, wrong_type).is_none());

    let string_type = custom_type(&mut rt, "text", string_codec);
    let text = get_section(&mut rt, string_type).unwrap();
    assert_eq!(rt.vm.text(text).unwrap(), "hello");

    let list_codec = call_method(
        &mut rt,
        string_codec,
        "com/mojang/serialization/Codec",
        "listOf",
        "()Lcom/mojang/serialization/Codec;",
        &[],
    );
    let list_type = custom_type(&mut rt, "list", list_codec);
    let list = get_section(&mut rt, list_type).unwrap();
    let items = rt.vm.obj(list).unwrap().elements.clone();
    assert_eq!(items.len(), 2);
    assert_eq!(rt.vm.text(items[0]).unwrap(), "a");
    assert_eq!(rt.vm.text(items[1]).unwrap(), "b");

    let x = text_value(&mut rt, "x");
    let field_codec = call_method(
        &mut rt,
        int_codec,
        "com/mojang/serialization/Codec",
        "fieldOf",
        "(Ljava/lang/String;)Lcom/mojang/serialization/MapCodec;",
        &[x],
    );
    let field_codec = call_method(
        &mut rt,
        field_codec,
        "com/mojang/serialization/MapCodec",
        "codec",
        "()Lcom/mojang/serialization/Codec;",
        &[],
    );
    let field_type = custom_type(&mut rt, "obj", field_codec);
    let field = get_section(&mut rt, field_type).unwrap();
    assert_eq!(rt.vm.obj(field).unwrap().get("#value"), Some(I(7)));

    let upper = rt.vm.alloc("java/util/function/Function").unwrap();
    rt.vm.obj_mut(upper).unwrap().lambda = Some(Lambda {
        name: "apply".into(),
        kind: 5,
        target: Method::new("java/lang/String", "toUpperCase", "()Ljava/lang/String;"),
        sam: "(Ljava/lang/Object;)Ljava/lang/Object;".into(),
        instantiated: "(Ljava/lang/String;)Ljava/lang/String;".into(),
    });
    let mapped_codec = call_method(
        &mut rt,
        string_codec,
        "com/mojang/serialization/Codec",
        "xmap",
        "(Ljava/util/function/Function;Ljava/util/function/Function;)Lcom/mojang/serialization/Codec;",
        &[upper, upper],
    );
    let mapped_type = custom_type(&mut rt, "text", mapped_codec);
    let mapped = get_section(&mut rt, mapped_type).unwrap();
    assert_eq!(rt.vm.text(mapped).unwrap(), "HELLO");
}

fn call_static(
    rt: &mut Runtime,
    owner: &str,
    name: &str,
    desc: &str,
    args: &[Value],
) -> Value {
    rt.vm
        .call_static(&mut rt.host, &Method::new(owner, name, desc), args)
        .unwrap()
}

fn call_method(
    rt: &mut Runtime,
    receiver: Value,
    owner: &str,
    name: &str,
    desc: &str,
    args: &[Value],
) -> Value {
    rt.vm
        .call(&mut rt.host, receiver, &Method::new(owner, name, desc), args)
        .unwrap()
}

fn static_field(rt: &mut Runtime, owner: &str, name: &str, desc: &str) -> Value {
    rt.host
        .get_static(&mut rt.vm, &Method::new(owner, name, desc))
        .unwrap()
        .unwrap()
}

fn ident(rt: &mut Runtime, name: &str) -> Value {
    rt.vm
        .intern("net/minecraft/resources/Identifier", name)
        .unwrap()
}

fn text_value(rt: &mut Runtime, text: &str) -> Value {
    rt.vm.string(text).unwrap()
}

fn byte_stream(rt: &mut Runtime, bytes: &[u8]) -> Value {
    let stream = rt.vm.alloc("java/io/ByteArrayInputStream").unwrap();
    rt.vm.obj_mut(stream).unwrap().bytes = bytes.to_vec();
    rt.vm.set(stream, "#pos", I(0)).unwrap();
    stream
}

fn tag_key(rt: &mut Runtime, name: &str) -> Value {
    let tag = rt.vm.alloc("net/minecraft/tags/TagKey").unwrap();
    let id = ident(rt, name);
    rt.vm.set(tag, "#id", id).unwrap();
    rt.vm.set(tag, "#registry", Null).unwrap();
    tag
}

#[test]
fn block_state_checks_host_block_tags() {
    let mut rt = runtime();
    let block = rt
        .vm
        .intern("net/minecraft/world/level/block/Block", "test:gem_block")
        .unwrap();
    let state = rt
        .vm
        .alloc("net/minecraft/world/level/block/state/BlockState")
        .unwrap();
    rt.vm.set(state, "#block", block).unwrap();
    let ruby = tag_key(&mut rt, "test:ruby");
    let matched = call_method(
        &mut rt,
        state,
        "net/minecraft/world/level/block/state/BlockState",
        "is",
        "(Lnet/minecraft/tags/TagKey;)Z",
        &[ruby],
    );
    assert_eq!(matched, I(1));
    let matched_block = call_method(
        &mut rt,
        state,
        "net/minecraft/world/level/block/state/BlockState",
        "is",
        "(Lnet/minecraft/world/level/block/Block;Lnet/minecraft/tags/TagKey;)Z",
        &[block, ruby],
    );
    assert_eq!(matched_block, I(1));
    let deep = rt
        .vm
        .intern("net/minecraft/world/level/block/Block", "test:deep_block")
        .unwrap();
    let deep_state = rt
        .vm
        .alloc("net/minecraft/world/level/block/state/BlockState")
        .unwrap();
    rt.vm.set(deep_state, "#block", deep).unwrap();
    let nested = tag_key(&mut rt, "test:nested");
    let nested_match = call_method(
        &mut rt,
        deep_state,
        "net/minecraft/world/level/block/state/BlockState",
        "is",
        "(Lnet/minecraft/tags/TagKey;)Z",
        &[nested],
    );
    assert_eq!(nested_match, I(1));
    let other = tag_key(&mut rt, "test:other");
    let unmatched = call_method(
        &mut rt,
        state,
        "net/minecraft/world/level/block/state/BlockState",
        "is",
        "(Lnet/minecraft/tags/TagKey;)Z",
        &[other],
    );
    assert_eq!(unmatched, I(0));
}

#[test]
fn resource_metadata_and_manager_bindings() {
    let mut rt = runtime();
    let json = br#"{"pack":{"description":"Test","pack_format":15},"custom":{"x":1}}"#;
    let stream = byte_stream(&mut rt, json);
    let metadata = call_static(
        &mut rt,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "fromJsonStream",
        "(Ljava/io/InputStream;)Lnet/minecraft/server/packs/resources/ResourceMetadata;",
        &[stream],
    );
    let pack_type = static_field(
        &mut rt,
        "net/minecraft/server/packs/metadata/MetadataSectionType",
        "PACK",
        "Lnet/minecraft/server/packs/metadata/MetadataSectionType;",
    );
    let name = call_method(
        &mut rt,
        pack_type,
        "net/minecraft/server/packs/metadata/MetadataSectionType",
        "name",
        "()Ljava/lang/String;",
        &[],
    );
    assert_eq!(rt.vm.text(name).unwrap(), "pack");
    let section = call_method(
        &mut rt,
        metadata,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "getSection",
        "(Lnet/minecraft/server/packs/metadata/MetadataSectionType;)Ljava/util/Optional;",
        &[pack_type],
    );
    let some = rt.vm.obj(section).unwrap().get("#some").unwrap();
    let pack_format = call_method(
        &mut rt,
        some,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "packFormat",
        "()I",
        &[],
    );
    assert_eq!(pack_format, I(15));
    let description = call_method(
        &mut rt,
        some,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "description",
        "()Lnet/minecraft/network/chat/Component;",
        &[],
    );
    let description_text = call_method(
        &mut rt,
        description,
        "net/minecraft/network/chat/Component",
        "getString",
        "()Ljava/lang/String;",
        &[],
    );
    assert_eq!(rt.vm.text(description_text).unwrap(), "Test");

    let empty = static_field(
        &mut rt,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "EMPTY",
        "Lnet/minecraft/server/packs/resources/ResourceMetadata;",
    );
    let empty_section = call_method(
        &mut rt,
        empty,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "getSection",
        "(Lnet/minecraft/server/packs/metadata/MetadataSectionType;)Ljava/util/Optional;",
        &[pack_type],
    );
    assert!(rt.vm.obj(empty_section).unwrap().get("#some").is_none());

    let builder = rt
        .vm
        .alloc("net/minecraft/server/packs/resources/ResourceMetadata$Builder")
        .unwrap();
    call_method(
        &mut rt,
        builder,
        "net/minecraft/server/packs/resources/ResourceMetadata$Builder",
        "<init>",
        "()V",
        &[],
    );
    let custom = text_value(&mut rt, "custom-value");
    call_method(
        &mut rt,
        builder,
        "net/minecraft/server/packs/resources/ResourceMetadata$Builder",
        "put",
        "(Lnet/minecraft/server/packs/metadata/MetadataSectionType;Ljava/lang/Object;)Lnet/minecraft/server/packs/resources/ResourceMetadata$Builder;",
        &[pack_type, custom],
    );
    let built = call_method(
        &mut rt,
        builder,
        "net/minecraft/server/packs/resources/ResourceMetadata$Builder",
        "build",
        "()Lnet/minecraft/server/packs/resources/ResourceMetadata;",
        &[],
    );
    let built_section = call_method(
        &mut rt,
        built,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "getSection",
        "(Lnet/minecraft/server/packs/metadata/MetadataSectionType;)Ljava/util/Optional;",
        &[pack_type],
    );
    assert_eq!(
        rt.vm
            .text(rt.vm.obj(built_section).unwrap().get("#some").unwrap())
            .unwrap(),
        "custom-value"
    );

    let list = rt.vm.sequence("java/util/List", &[pack_type]).unwrap();
    let copied = call_method(
        &mut rt,
        metadata,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "copySections",
        "(Ljava/util/List;)Lnet/minecraft/server/packs/resources/ResourceMetadata;",
        &[list],
    );
    let copied_section = call_method(
        &mut rt,
        copied,
        "net/minecraft/server/packs/resources/ResourceMetadata",
        "getSection",
        "(Lnet/minecraft/server/packs/metadata/MetadataSectionType;)Ljava/util/Optional;",
        &[pack_type],
    );
    assert!(rt.vm.obj(copied_section).unwrap().get("#some").is_some());

    let map = rt.vm.sequence("java/util/HashMap", &[]).unwrap();
    let manager = call_static(
        &mut rt,
        "net/minecraft/server/packs/resources/ResourceManager",
        "fromMap",
        "(Ljava/util/Map;)Lnet/minecraft/server/packs/resources/ResourceManager;",
        &[map],
    );
    let data_id = ident(&mut rt, "test:data.txt");
    let opt = call_method(
        &mut rt,
        manager,
        "net/minecraft/server/packs/resources/ResourceManager",
        "getResource",
        "(Lnet/minecraft/resources/Identifier;)Ljava/util/Optional;",
        &[data_id],
    );
    let resource = rt.vm.obj(opt).unwrap().get("#some").unwrap();
    let resource_stream = call_method(
        &mut rt,
        resource,
        "net/minecraft/server/packs/resources/Resource",
        "open",
        "()Ljava/io/InputStream;",
        &[],
    );
    assert_eq!(read_all(&mut rt, resource_stream), b"hello");
    let reader = call_method(
        &mut rt,
        resource,
        "net/minecraft/server/packs/resources/Resource",
        "openAsReader",
        "()Ljava/io/BufferedReader;",
        &[],
    );
    let line = call_method(
        &mut rt,
        reader,
        "java/io/BufferedReader",
        "readLine",
        "()Ljava/lang/String;",
        &[],
    );
    assert_eq!(rt.vm.text(line).unwrap(), "hello");
    let location = call_method(
        &mut rt,
        resource,
        "net/minecraft/server/packs/resources/Resource",
        "getLocation",
        "()Lnet/minecraft/resources/Identifier;",
        &[],
    );
    assert_eq!(rt.vm.text(location).unwrap(), "test:data.txt");
    let pack_id = call_method(
        &mut rt,
        resource,
        "net/minecraft/server/packs/resources/Resource",
        "getPackId",
        "()Ljava/lang/String;",
        &[],
    );
    assert_eq!(rt.vm.text(pack_id).unwrap(), "nclr");
    let resource_metadata = call_method(
        &mut rt,
        resource,
        "net/minecraft/server/packs/resources/Resource",
        "metadata",
        "()Lnet/minecraft/server/packs/resources/ResourceMetadata;",
        &[],
    );
    assert!(rt.vm.obj(resource_metadata).unwrap().get("#empty").is_some());
    let pack = call_method(
        &mut rt,
        resource,
        "net/minecraft/server/packs/resources/Resource",
        "getPack",
        "()Lnet/minecraft/server/packs/PackResources;",
        &[],
    );
    let pack_name = call_method(
        &mut rt,
        pack,
        "net/minecraft/server/packs/PackResources",
        "getId",
        "()Ljava/lang/String;",
        &[],
    );
    assert_eq!(rt.vm.text(pack_name).unwrap(), "nclr");
    let client_pack_type = static_field(
        &mut rt,
        "net/minecraft/server/packs/PackType",
        "CLIENT_RESOURCES",
        "Lnet/minecraft/server/packs/PackType;",
    );
    let pack_namespace = text_value(&mut rt, "test");
    let pack_path = text_value(&mut rt, "");
    let pack_suffix = text_value(&mut rt, ".txt");
    let pack_list = call_method(
        &mut rt,
        pack,
        "net/minecraft/server/packs/PackResources",
        "listResources",
        "(Lnet/minecraft/server/packs/PackType;Ljava/lang/String;Ljava/lang/String;Lnet/fabricmc/fabric/api/resource/v1/ResourceType;)Ljava/util/stream/Stream;",
        &[client_pack_type, pack_namespace, pack_path, pack_suffix],
    );
    let pack_ids = rt.vm.obj(pack_list).unwrap().elements.clone();
    assert!(pack_ids.iter().any(|v| rt.vm.text(*v).unwrap() == "test:data"));
    let pack_resource = call_method(
        &mut rt,
        pack,
        "net/minecraft/server/packs/PackResources",
        "getResource",
        "(Lnet/minecraft/server/packs/PackType;Lnet/minecraft/resources/Identifier;)Ljava/util/Optional;",
        &[client_pack_type, data_id],
    );
    assert!(rt.vm.obj(pack_resource).unwrap().get("#some").is_some());
    let pack_meta = call_method(
        &mut rt,
        pack,
        "net/minecraft/server/packs/PackResources",
        "getMetadataSection",
        "(Lnet/minecraft/server/packs/metadata/MetadataSectionType;)Ljava/util/Optional;",
        &[pack_type],
    );
    let pack_meta_section = rt.vm.obj(pack_meta).unwrap().get("#some").unwrap();
    let pack_meta_format = call_method(
        &mut rt,
        pack_meta_section,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "packFormat",
        "()I",
        &[],
    );
    assert_eq!(pack_meta_format, I(15));
    let pack_meta_description = call_method(
        &mut rt,
        pack_meta_section,
        "net/minecraft/server/packs/metadata/pack/PackMetadataSection",
        "description",
        "()Lnet/minecraft/network/chat/Component;",
        &[],
    );
    let pack_meta_text = call_method(
        &mut rt,
        pack_meta_description,
        "net/minecraft/network/chat/Component",
        "getString",
        "()Ljava/lang/String;",
        &[],
    );
    assert_eq!(rt.vm.text(pack_meta_text).unwrap(), "Test Pack");
    let namespaces = call_method(
        &mut rt,
        pack,
        "net/minecraft/server/packs/PackResources",
        "getNamespaces",
        "()Ljava/util/Set;",
        &[],
    );
    assert!(rt
        .vm
        .obj(namespaces)
        .unwrap()
        .elements
        .iter()
        .any(|v| rt.vm.text(*v).unwrap() == "test"));
    let known = call_method(
        &mut rt,
        resource,
        "net/minecraft/server/packs/resources/Resource",
        "getKnownPackInfo",
        "()Ljava/util/Optional;",
        &[],
    );
    assert!(rt.vm.obj(known).unwrap().get("#some").is_none());

    let manager_namespaces = call_method(
        &mut rt,
        manager,
        "net/minecraft/server/packs/resources/ResourceManager",
        "getAllNamespaces",
        "()Ljava/util/Set;",
        &[],
    );
    assert!(rt
        .vm
        .obj(manager_namespaces)
        .unwrap()
        .elements
        .iter()
        .any(|v| rt.vm.text(*v).unwrap() == "test"));
    let all = call_method(
        &mut rt,
        manager,
        "net/minecraft/server/packs/resources/ResourceManager",
        "getAllResources",
        "(Lnet/minecraft/resources/Identifier;)Ljava/util/List;",
        &[data_id],
    );
    assert_eq!(rt.vm.obj(all).unwrap().elements.len(), 1);
    let starting = text_value(&mut rt, "dir");
    let found = call_method(
        &mut rt,
        manager,
        "net/minecraft/server/packs/resources/ResourceManager",
        "findResources",
        "(Ljava/lang/String;Ljava/util/function/Predicate;)Ljava/util/Map;",
        &[starting, Null],
    );
    let pairs = rt.vm.obj(found).unwrap().elements.clone();
    assert_eq!(pairs.len(), 2);
    assert_eq!(rt.vm.text(pairs[0]).unwrap(), "test:dir/nested.dat");
    let found_stacks = call_method(
        &mut rt,
        manager,
        "net/minecraft/server/packs/resources/ResourceManager",
        "findAllResources",
        "(Ljava/lang/String;Ljava/util/function/Predicate;)Ljava/util/Map;",
        &[starting, Null],
    );
    let stack_pairs = rt.vm.obj(found_stacks).unwrap().elements.clone();
    assert_eq!(stack_pairs.len(), 2);
    assert_eq!(rt.vm.obj(stack_pairs[1]).unwrap().elements.len(), 1);
    let packs = call_method(
        &mut rt,
        manager,
        "net/minecraft/server/packs/resources/ResourceManager",
        "streamResourcePacks",
        "()Ljava/util/stream/Stream;",
        &[],
    );
    assert_eq!(rt.vm.obj(packs).unwrap().elements.len(), 1);

    let empty_manager = static_field(
        &mut rt,
        "net/minecraft/server/packs/resources/ResourceManager$Empty",
        "INSTANCE",
        "Lnet/minecraft/server/packs/resources/ResourceManager$Empty;",
    );
    let empty_opt = call_method(
        &mut rt,
        empty_manager,
        "net/minecraft/server/packs/resources/ResourceManager$Empty",
        "getResource",
        "(Lnet/minecraft/resources/Identifier;)Ljava/util/Optional;",
        &[data_id],
    );
    assert!(rt.vm.obj(empty_opt).unwrap().get("#some").is_none());
    let empty_namespaces = call_method(
        &mut rt,
        empty_manager,
        "net/minecraft/server/packs/resources/ResourceManager$Empty",
        "getAllNamespaces",
        "()Ljava/util/Set;",
        &[],
    );
    assert!(rt.vm.obj(empty_namespaces).unwrap().elements.is_empty());

    let provider = static_field(
        &mut rt,
        "net/minecraft/server/packs/resources/ResourceProvider",
        "EMPTY",
        "Lnet/minecraft/server/packs/resources/ResourceProvider;",
    );
    let provider_opt = call_method(
        &mut rt,
        provider,
        "net/minecraft/server/packs/resources/ResourceProvider",
        "getResource",
        "(Lnet/minecraft/resources/Identifier;)Ljava/util/Optional;",
        &[data_id],
    );
    assert!(rt.vm.obj(provider_opt).unwrap().get("#some").is_none());
    let factory = static_field(
        &mut rt,
        "net/minecraft/server/packs/resources/ResourceFactory",
        "MISSING",
        "Lnet/minecraft/server/packs/resources/ResourceFactory;",
    );
    assert!(rt
        .vm
        .call(
            &mut rt.host,
            factory,
            &Method::new(
                "net/minecraft/server/packs/resources/ResourceFactory",
                "open",
                "(Lnet/minecraft/resources/Identifier;)Ljava/io/InputStream;",
            ),
            &[data_id],
        )
        .is_err());
}

#[test]
fn fluid_storage_util_and_lookup_bindings() {
    let mut rt = runtime();
    let water = rt
        .vm
        .intern("net/minecraft/world/level/material/Fluid", "minecraft:water")
        .unwrap();
    let water_variant = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant",
        "of",
        "(Lnet/minecraft/world/level/material/Fluid;)Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
        &[water],
    );
    let blank = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant",
        "blank",
        "()Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
        &[],
    );
    let storage = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "withFixedCapacity",
        "(JLjava/lang/Runnable;)Lnet/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage;",
        &[J(1000), Null],
    );
    let inserted = call_method(
        &mut rt,
        storage,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "insert",
        "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;JLnet/fabricmc/fabric/api/transfer/v1/transaction/TransactionContext;)J",
        &[water_variant, J(300), Null],
    );
    assert_eq!(inserted, J(300));
    let amount = call_method(
        &mut rt,
        storage,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "getAmount",
        "()J",
        &[],
    );
    assert_eq!(amount, J(300));
    let resource = call_method(
        &mut rt,
        storage,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "getResource",
        "()Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
        &[],
    );
    assert_eq!(rt.vm.text(resource).unwrap(), "minecraft:water");

    let saved = rt.vm.alloc("java/util/HashMap").unwrap();
    call_method(
        &mut rt,
        storage,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "writeValue",
        "(Ljava/lang/Object;)V",
        &[saved],
    );
    assert_eq!(
        rt.vm.obj(saved).unwrap().get("#amount").unwrap(),
        J(300)
    );
    let loaded = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "withFixedCapacity",
        "(JLjava/lang/Runnable;)Lnet/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage;",
        &[J(1000), Null],
    );
    call_method(
        &mut rt,
        loaded,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "readValue",
        "(Ljava/lang/Object;)V",
        &[saved],
    );
    let loaded_amount = call_method(
        &mut rt,
        loaded,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "getAmount",
        "()J",
        &[],
    );
    assert_eq!(loaded_amount, J(300));

    let block_storage = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "withFixedCapacity",
        "(JLjava/lang/Runnable;)Lnet/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage;",
        &[J(1000), Null],
    );
    call_method(
        &mut rt,
        block_storage,
        "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
        "insert",
        "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;JLnet/fabricmc/fabric/api/transfer/v1/transaction/TransactionContext;)J",
        &[water_variant, J(300), Null],
    );
    let stack = rt.vm.alloc("net/minecraft/world/item/ItemStack").unwrap();
    rt.vm.set(stack, "#variant", blank).unwrap();
    rt.vm.set(stack, "#amount", J(0)).unwrap();
    rt.vm.set(stack, "#capacity", J(1000)).unwrap();
    let inventory = rt.vm.alloc("net/minecraft/world/entity/player/Inventory").unwrap();
    rt.vm.set(inventory, "selected", I(0)).unwrap();
    let items = rt.vm.sequence("java/util/List", &[stack]).unwrap();
    rt.vm.set(inventory, "#items", items).unwrap();
    let player = rt.vm.alloc("net/minecraft/world/entity/player/Player").unwrap();
    rt.vm.set(player, "inventory", inventory).unwrap();
    let hand = rt
        .vm
        .intern("net/minecraft/world/InteractionHand", "MAIN_HAND")
        .unwrap();
    let moved = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/FluidStorageUtil",
        "interactWithFluidStorage",
        "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidStorage;Lnet/minecraft/world/entity/player/Player;Lnet/minecraft/world/InteractionHand;)Z",
        &[block_storage, player, hand],
    );
    assert_eq!(moved, I(1));
    assert_eq!(rt.vm.obj(block_storage).unwrap().get("#amount").unwrap(), J(0));
    assert_eq!(rt.vm.obj(stack).unwrap().get("#amount").unwrap(), J(300));
    assert_eq!(rt.vm.text(rt.vm.obj(stack).unwrap().get("#variant").unwrap()).unwrap(), "minecraft:water");
    let moved_back = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/transfer/v1/fluid/FluidStorageUtil",
        "interactWithFluidStorage",
        "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidStorage;Lnet/minecraft/world/entity/player/Player;Lnet/minecraft/world/InteractionHand;)Z",
        &[block_storage, player, hand],
    );
    assert_eq!(moved_back, I(1));
    assert_eq!(rt.vm.obj(block_storage).unwrap().get("#amount").unwrap(), J(300));
    assert_eq!(rt.vm.obj(stack).unwrap().get("#amount").unwrap(), J(0));

    let block_lookup_id = ident(&mut rt, "fabric:fluid_storage/sided");
    let lookup = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup",
        "get",
        "(Lnet/minecraft/resources/Identifier;Ljava/lang/Class;Ljava/lang/Class;)Lnet/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup;",
        &[block_lookup_id, Null, Null],
    );
    let block = rt
        .vm
        .intern("net/minecraft/world/level/block/Block", "test:tank")
        .unwrap();
    let blocks = rt
        .vm
        .sequence("[Lnet/minecraft/world/level/block/Block;", &[block])
        .unwrap();
    call_method(
        &mut rt,
        lookup,
        "net/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup",
        "registerSelf",
        "([Lnet/minecraft/world/level/block/Block;)V",
        &[blocks],
    );
    let state = rt
        .vm
        .alloc("net/minecraft/world/level/block/state/BlockState")
        .unwrap();
    rt.vm.set(state, "#block", block).unwrap();
    let level = rt.vm.alloc("net/minecraft/world/level/Level").unwrap();
    rt.vm.set(level, "#state", state).unwrap();
    let pos = rt.vm.alloc("net/minecraft/core/BlockPos").unwrap();
    let found = call_method(
        &mut rt,
        lookup,
        "net/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup",
        "find",
        "(Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Ljava/lang/Object;)Ljava/lang/Object;",
        &[level, pos, Null],
    );
    assert_eq!(found, block);

    let world_dir = std::env::temp_dir().join(format!("hzr-world-guest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&world_dir);
    std::fs::create_dir_all(world_dir.join("net/minecraft/core")).unwrap();
    std::fs::create_dir_all(world_dir.join("net/minecraft/world/level/block/state")).unwrap();
    std::fs::create_dir_all(world_dir.join("net/minecraft/world/level/block/entity")).unwrap();
    std::fs::write(
        world_dir.join("net/minecraft/core/BlockPos.java"),
        "package net.minecraft.core; public class BlockPos {}",
    )
    .unwrap();
    std::fs::write(
        world_dir.join("net/minecraft/world/level/block/state/BlockState.java"),
        "package net.minecraft.world.level.block.state; public class BlockState {}",
    )
    .unwrap();
    std::fs::write(
        world_dir.join("net/minecraft/world/level/block/entity/BlockEntity.java"),
        "package net.minecraft.world.level.block.entity; public class BlockEntity {}",
    )
    .unwrap();
    std::fs::write(
        world_dir.join("WorldGuest.java"),
        r#"import net.minecraft.core.BlockPos;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.entity.BlockEntity;
public class WorldGuest {
    public BlockState state;
    public BlockEntity entity;
    public BlockState getBlockState(BlockPos pos) { return state; }
    public BlockEntity getBlockEntity(BlockPos pos) { return entity; }
}"#,
    )
    .unwrap();
    let status = std::process::Command::new("javac")
        .arg("-d")
        .arg(&world_dir)
        .arg(world_dir.join("net/minecraft/core/BlockPos.java"))
        .arg(world_dir.join("net/minecraft/world/level/block/state/BlockState.java"))
        .arg(world_dir.join("net/minecraft/world/level/block/entity/BlockEntity.java"))
        .arg(world_dir.join("WorldGuest.java"))
        .status()
        .expect("javac must be available for the world guest");
    assert!(status.success(), "javac failed for the world guest");
    let mut world_classes = Classes::default();
    world_classes
        .insert(&std::fs::read(world_dir.join("WorldGuest.class")).unwrap())
        .unwrap();
    let mut world_rt = runtime_with_classes(world_classes);
    let world_lookup_id = ident(&mut world_rt, "fabric:fluid_storage/sided");
    let world_lookup = call_static(
        &mut world_rt,
        "net/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup",
        "get",
        "(Lnet/minecraft/resources/Identifier;Ljava/lang/Class;Ljava/lang/Class;)Lnet/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup;",
        &[world_lookup_id, Null, Null],
    );
    let world_block = world_rt
        .vm
        .intern("net/minecraft/world/level/block/Block", "test:world_tank")
        .unwrap();
    let world_blocks = world_rt
        .vm
        .sequence("[Lnet/minecraft/world/level/block/Block;", &[world_block])
        .unwrap();
    call_method(
        &mut world_rt,
        world_lookup,
        "net/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup",
        "registerSelf",
        "([Lnet/minecraft/world/level/block/Block;)V",
        &[world_blocks],
    );
    let world_state = world_rt
        .vm
        .alloc("net/minecraft/world/level/block/state/BlockState")
        .unwrap();
    world_rt.vm.set(world_state, "#block", world_block).unwrap();
    let world_level = world_rt.vm.alloc("WorldGuest").unwrap();
    world_rt.vm.set(world_level, "state", world_state).unwrap();
    world_rt.vm.set(world_level, "entity", Null).unwrap();
    let world_pos = world_rt.vm.alloc("net/minecraft/core/BlockPos").unwrap();
    let world_found = call_method(
        &mut world_rt,
        world_lookup,
        "net/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup",
        "find",
        "(Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Ljava/lang/Object;)Ljava/lang/Object;",
        &[world_level, world_pos, Null],
    );
    assert_eq!(world_found, world_block);

    let world_be_type = world_rt
        .vm
        .intern("net/minecraft/world/level/block/entity/BlockEntityType", "test:world_tank")
        .unwrap();
    let world_be_types = world_rt
        .vm
        .sequence("[Lnet/minecraft/world/level/block/entity/BlockEntityType;", &[world_be_type])
        .unwrap();
    call_method(
        &mut world_rt,
        world_lookup,
        "net/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup",
        "registerSelf",
        "([Lnet/minecraft/world/level/block/entity/BlockEntityType;)V",
        &[world_be_types],
    );
    let world_entity = world_rt
        .vm
        .alloc("net/minecraft/world/level/block/entity/BlockEntity")
        .unwrap();
    let world_entity_id = ident(&mut world_rt, "test:world_tank");
    world_rt.vm.set(world_entity, "#id", world_entity_id).unwrap();
    world_rt.vm.set(world_level, "state", Null).unwrap();
    world_rt.vm.set(world_level, "entity", world_entity).unwrap();
    let world_entity_found = call_method(
        &mut world_rt,
        world_lookup,
        "net/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup",
        "find",
        "(Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Ljava/lang/Object;)Ljava/lang/Object;",
        &[world_level, world_pos, Null],
    );
    assert_eq!(world_entity_found, world_entity);
    let _ = std::fs::remove_dir_all(&world_dir);

    let item_lookup_id = ident(&mut rt, "fabric:fluid_storage/item");
    let item_lookup = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/lookup/v1/item/ItemApiLookup",
        "get",
        "(Lnet/minecraft/resources/Identifier;Ljava/lang/Class;Ljava/lang/Class;)Lnet/fabricmc/fabric/api/lookup/v1/item/ItemApiLookup;",
        &[item_lookup_id, Null, Null],
    );
    let item = rt
        .vm
        .intern("net/minecraft/world/item/Item", "test:gem")
        .unwrap();
    let item_array = rt
        .vm
        .sequence("[Lnet/minecraft/world/item/Item;", &[item])
        .unwrap();
    call_method(
        &mut rt,
        item_lookup,
        "net/fabricmc/fabric/api/lookup/v1/item/ItemApiLookup",
        "registerSelf",
        "([Lnet/minecraft/world/item/Item;)V",
        &[item_array],
    );
    let item_stack = rt.vm.alloc("net/minecraft/world/item/ItemStack").unwrap();
    rt.vm.set(item_stack, "#item", item).unwrap();
    let found_item = call_method(
        &mut rt,
        item_lookup,
        "net/fabricmc/fabric/api/lookup/v1/item/ItemApiLookup",
        "find",
        "(Lnet/minecraft/world/item/ItemStack;Ljava/lang/Object;)Ljava/lang/Object;",
        &[item_stack, Null],
    );
    assert_eq!(found_item, item);
}

#[test]
fn recipe_and_custom_ingredient_bindings() {
    let mut rt = runtime();
    let gem = rt
        .vm
        .intern("net/minecraft/world/item/Item", "test:gem")
        .unwrap();
    let gem_stack = rt.vm.alloc("net/minecraft/world/item/ItemStack").unwrap();
    rt.vm.set(gem_stack, "#item", gem).unwrap();
    rt.vm.set(gem_stack, "#count", I(1)).unwrap();
    let ingredient = call_static(
        &mut rt,
        "net/minecraft/world/item/crafting/Ingredient",
        "of",
        "(Lnet/minecraft/world/item/Item;)Lnet/minecraft/world/item/crafting/Ingredient;",
        &[gem],
    );
    let matched = call_method(
        &mut rt,
        ingredient,
        "net/minecraft/world/item/crafting/Ingredient",
        "test",
        "(Lnet/minecraft/world/item/ItemStack;)Z",
        &[gem_stack],
    );
    assert_eq!(matched, I(1));
    let empty = call_method(
        &mut rt,
        ingredient,
        "net/minecraft/world/item/crafting/Ingredient",
        "isEmpty",
        "()Z",
        &[],
    );
    assert_eq!(empty, I(0));

    let custom = rt
        .vm
        .alloc("net/fabricmc/fabric/api/recipe/v1/ingredient/CustomIngredient")
        .unwrap();
    let stacks = rt
        .vm
        .sequence("[Lnet/minecraft/world/item/ItemStack;", &[gem_stack])
        .unwrap();
    rt.vm.set(custom, "#stacks", stacks).unwrap();
    let custom_match = call_method(
        &mut rt,
        custom,
        "net/fabricmc/fabric/api/recipe/v1/ingredient/CustomIngredient",
        "test",
        "(Lnet/minecraft/world/item/ItemStack;)Z",
        &[gem_stack],
    );
    assert_eq!(custom_match, I(1));
    let custom_items = call_method(
        &mut rt,
        custom,
        "net/fabricmc/fabric/api/recipe/v1/ingredient/CustomIngredient",
        "items",
        "()Ljava/util/stream/Stream;",
        &[],
    );
    assert_eq!(rt.vm.obj(custom_items).unwrap().elements.len(), 1);
    let requires = call_method(
        &mut rt,
        custom,
        "net/fabricmc/fabric/api/recipe/v1/ingredient/CustomIngredient",
        "requiresTesting",
        "()Z",
        &[],
    );
    assert_eq!(requires, I(1));
    let vanilla = call_method(
        &mut rt,
        custom,
        "net/fabricmc/fabric/api/recipe/v1/ingredient/CustomIngredient",
        "toVanilla",
        "()Lnet/minecraft/world/item/crafting/Ingredient;",
        &[],
    );
    assert_eq!(rt.vm.text(vanilla).unwrap(), "custom");

    let tag_custom = rt
        .vm
        .alloc("net/fabricmc/fabric/api/recipe/v1/ingredient/CustomIngredient")
        .unwrap();
    let ruby = tag_key(&mut rt, "test:ruby");
    rt.vm.set(tag_custom, "#tag", ruby).unwrap();
    let tag_match = call_method(
        &mut rt,
        tag_custom,
        "net/fabricmc/fabric/api/recipe/v1/ingredient/CustomIngredient",
        "test",
        "(Lnet/minecraft/world/item/ItemStack;)Z",
        &[gem_stack],
    );
    assert_eq!(tag_match, I(1));

    let recipe = rt
        .vm
        .alloc("net/minecraft/world/item/crafting/Recipe")
        .unwrap();
    let ingredients = rt.vm.sequence("java/util/List", &[ingredient]).unwrap();
    rt.vm.set(recipe, "#ingredients", ingredients).unwrap();
    rt.vm.set(recipe, "#result", gem_stack).unwrap();
    let serializer = rt
        .vm
        .intern("net/minecraft/world/item/crafting/RecipeSerializer", "test:serializer")
        .unwrap();
    rt.vm.set(recipe, "#serializer", serializer).unwrap();
    let recipe_type = rt
        .vm
        .intern("net/minecraft/world/item/crafting/RecipeType", "test:type")
        .unwrap();
    rt.vm.set(recipe, "#type", recipe_type).unwrap();
    let display = rt
        .vm
        .alloc("net/minecraft/world/item/crafting/display/RecipeDisplay")
        .unwrap();
    rt.vm.set(recipe, "#display", display).unwrap();
    let got_serializer = call_method(
        &mut rt,
        recipe,
        "net/minecraft/world/item/crafting/Recipe",
        "getSerializer",
        "()Lnet/minecraft/world/item/crafting/RecipeSerializer;",
        &[],
    );
    assert_eq!(got_serializer, serializer);
    let got_type = call_method(
        &mut rt,
        recipe,
        "net/minecraft/world/item/crafting/Recipe",
        "getType",
        "()Lnet/minecraft/world/item/crafting/RecipeType;",
        &[],
    );
    assert_eq!(got_type, recipe_type);
    let got_result = call_method(
        &mut rt,
        recipe,
        "net/minecraft/world/item/crafting/Recipe",
        "getResultItem",
        "(Lnet/minecraft/core/RegistryAccess;)Lnet/minecraft/world/item/ItemStack;",
        &[Null],
    );
    assert_eq!(got_result, gem_stack);
    let input = rt
        .vm
        .alloc("net/minecraft/world/item/crafting/CraftingInput")
        .unwrap();
    let input_items = rt.vm.sequence("java/util/List", &[gem_stack]).unwrap();
    rt.vm.set(input, "#items", input_items).unwrap();
    let matches = call_method(
        &mut rt,
        recipe,
        "net/minecraft/world/item/crafting/Recipe",
        "matches",
        "(Lnet/minecraft/world/item/crafting/CraftingInput;Lnet/minecraft/world/level/Level;)Z",
        &[input, Null],
    );
    assert_eq!(matches, I(1));
    let assembled = call_method(
        &mut rt,
        recipe,
        "net/minecraft/world/item/crafting/Recipe",
        "assemble",
        "(Lnet/minecraft/world/item/crafting/CraftingInput;Lnet/minecraft/core/RegistryAccess;)Lnet/minecraft/world/item/ItemStack;",
        &[input, Null],
    );
    assert_eq!(assembled, gem_stack);
    let got_display = call_method(
        &mut rt,
        recipe,
        "net/minecraft/world/item/crafting/Recipe",
        "display",
        "()Lnet/minecraft/world/item/crafting/display/RecipeDisplay;",
        &[],
    );
    assert_eq!(got_display, display);

    let manager = rt
        .vm
        .alloc("net/minecraft/world/item/crafting/RecipeManager")
        .unwrap();
    let recipe_for = call_method(
        &mut rt,
        manager,
        "net/minecraft/world/item/crafting/RecipeManager",
        "getRecipeFor",
        "(Lnet/minecraft/world/item/crafting/RecipeType;Lnet/minecraft/world/item/crafting/RecipeInput;Lnet/minecraft/world/level/Level;)Ljava/util/Optional;",
        &[Null, Null, Null],
    );
    assert!(rt.vm.obj(recipe_for).unwrap().get("#some").is_none());
    let all = call_method(
        &mut rt,
        manager,
        "net/minecraft/world/item/crafting/RecipeManager",
        "getAllRecipesFor",
        "(Lnet/minecraft/world/item/crafting/RecipeType;)Ljava/util/List;",
        &[Null],
    );
    assert!(rt.vm.obj(all).unwrap().elements.is_empty());
    let fabric_manager = rt
        .vm
        .alloc("net/fabricmc/fabric/api/recipe/v1/FabricRecipeManager")
        .unwrap();
    let recipes = call_method(
        &mut rt,
        fabric_manager,
        "net/fabricmc/fabric/api/recipe/v1/FabricRecipeManager",
        "getRecipes",
        "()Ljava/util/stream/Stream;",
        &[],
    );
    assert!(rt.vm.obj(recipes).unwrap().elements.is_empty());
    let by_type = call_method(
        &mut rt,
        fabric_manager,
        "net/fabricmc/fabric/api/recipe/v1/FabricRecipeManager",
        "byType",
        "(Lnet/minecraft/world/item/crafting/RecipeType;)Ljava/util/Map;",
        &[Null],
    );
    assert!(rt.vm.obj(by_type).unwrap().elements.is_empty());
    let access_manager = call_static(
        &mut rt,
        "net/fabricmc/fabric/api/recipe/v1/FabricRecipeAccess",
        "getRecipeManager",
        "()Lnet/minecraft/world/item/crafting/RecipeManager;",
        &[],
    );
    assert_eq!(rt.vm.kind(access_manager).unwrap(), "net/minecraft/world/item/crafting/RecipeManager");
    let holder = rt
        .vm
        .alloc("net/minecraft/world/item/crafting/RecipeHolder")
        .unwrap();
    let recipe_id = ident(&mut rt, "test:recipe");
    call_method(
        &mut rt,
        holder,
        "net/minecraft/world/item/crafting/RecipeHolder",
        "<init>",
        "(Lnet/minecraft/resources/Identifier;Lnet/minecraft/world/item/crafting/Recipe;)V",
        &[recipe_id, recipe],
    );
    let holder_id = call_method(
        &mut rt,
        holder,
        "net/minecraft/world/item/crafting/RecipeHolder",
        "id",
        "()Lnet/minecraft/resources/Identifier;",
        &[],
    );
    assert_eq!(holder_id, recipe_id);
    let holder_value = call_method(
        &mut rt,
        holder,
        "net/minecraft/world/item/crafting/RecipeHolder",
        "value",
        "()Lnet/minecraft/world/item/crafting/Recipe;",
        &[],
    );
    assert_eq!(holder_value, recipe);
}
