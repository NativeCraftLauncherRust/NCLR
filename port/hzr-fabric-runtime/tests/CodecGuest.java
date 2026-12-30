import com.mojang.datafixers.util.Pair;
import com.mojang.serialization.*;
import com.mojang.serialization.codecs.*;
import java.util.*;

public class CodecGuest {
    public record TestRecord(String name, int count, Optional<String> note) {}

    static final MapCodec<TestRecord> MAP_CODEC = RecordCodecBuilder.mapCodec(instance ->
        instance.group(
            Codec.STRING.fieldOf("name").forGetter(TestRecord::name),
            Codec.INT.optionalFieldOf("count", 1).forGetter(TestRecord::count),
            Codec.STRING.optionalFieldOf("note").forGetter(TestRecord::note)
        ).apply(instance, TestRecord::new)
    );

    static final Codec<TestRecord> CODEC = MAP_CODEC.codec();

    static String main() {
        StringBuilder out = new StringBuilder();
        DataResult<Integer> good = Codec.INT.parse(JavaOps.INSTANCE, 42);
        out.append("int=").append(good.getOrThrow()).append(';');
        DataResult<Integer> bad = Codec.INT.parse(JavaOps.INSTANCE, "x");
        out.append("bad=").append(bad.isError()).append(';');
        out.append("intEnc=").append(Codec.INT.encodeStart(JavaOps.INSTANCE, 7).getOrThrow()).append(';');
        DataResult<String> str = Codec.STRING.parse(JavaOps.INSTANCE, "hello");
        out.append("str=").append(str.getOrThrow()).append(';');

        LinkedHashMap<String, Object> map = new LinkedHashMap<>();
        map.put("name", "Alex");
        map.put("note", "hi");
        DataResult<TestRecord> parsed = CODEC.parse(JavaOps.INSTANCE, map);
        TestRecord rec = parsed.getOrThrow();
        out.append("rec=").append(rec.name()).append(',').append(rec.count()).append(',').append(rec.note().orElse("none")).append(';');
        DataResult<Object> encoded = CODEC.encodeStart(JavaOps.INSTANCE, rec);
        out.append("enc=").append(encoded.getOrThrow()).append(';');

        LinkedHashMap<String, Object> partialMap = new LinkedHashMap<>();
        partialMap.put("name", "Steve");
        TestRecord rec2 = CODEC.parse(JavaOps.INSTANCE, partialMap).getOrThrow();
        out.append("defaults=").append(rec2.name()).append(',').append(rec2.count()).append(',').append(rec2.note().orElse("none")).append(';');

        DataResult<TestRecord> missing = CODEC.parse(JavaOps.INSTANCE, new LinkedHashMap<String, Object>());
        out.append("missing=").append(missing.isError()).append(';');

        Codec<Integer> mapped = Codec.INT.xmap(i -> i * 2, i -> i / 2);
        out.append("xmap=").append(mapped.parse(JavaOps.INSTANCE, 21).getOrThrow()).append(';');
        out.append("xmapEnc=").append(mapped.encodeStart(JavaOps.INSTANCE, 42).getOrThrow()).append(';');

        Codec<List<Integer>> listCodec = Codec.INT.listOf();
        ArrayList<Integer> list = new ArrayList<>();
        list.add(1);
        list.add(2);
        out.append("list=").append(listCodec.parse(JavaOps.INSTANCE, list).getOrThrow()).append(';');
        out.append("listEnc=").append(listCodec.encodeStart(JavaOps.INSTANCE, list).getOrThrow()).append(';');

        out.append("data=");
        DataResult<Integer> ok = DataResult.success(5);
        out.append(ok.map(x -> x + 1).getOrThrow()).append(',');
        DataResult<Integer> err = DataResult.error(() -> "boom");
        out.append(err.isError()).append(',');
        out.append(err.error().get().message()).append(',');
        out.append(err.mapError(m -> m + "!").error().get().message()).append(',');
        DataResult<Integer> partial = DataResult.error(() -> "p", 7);
        out.append(partial.resultOrPartial().orElse(-1)).append(',');
        out.append(partial.result().orElse(-1)).append(',');
        out.append(partial.hasResultOrPartial()).append(',');
        out.append(partial.getPartialOrThrow()).append(',');
        out.append(partial.map(x -> x * 2).getPartialOrThrow()).append(',');
        StringBuilder log = new StringBuilder();
        DataResult<Integer> promoted = partial.promotePartial(m -> log.append("p:"));
        out.append(promoted.getOrThrow()).append(',');
        DataResult<Integer> err2 = DataResult.error(() -> "bad");
        out.append(err2.resultOrPartial(m -> log.append("e:")).orElse(-1)).append(',');
        out.append(log).append(',');
        out.append(ok.apply2stable((a, b) -> a + b, DataResult.success(3)).getOrThrow()).append(',');
        out.append(ok.flatMap(x -> DataResult.success(x * 3)).getOrThrow()).append(',');
        out.append(DataResult.appendMessages("a", "b")).append(',');
        out.append(ok.setPartial(9).getOrThrow()).append(',');
        out.append(ok.setLifecycle(Lifecycle.stable()).getOrThrow()).append(',');
        out.append(DataResult.success(11).isSuccess()).append(';');

        out.append("comb=");
        Codec<Integer> even = Codec.INT.comapFlatMap(
            i -> i >= 0 ? DataResult.success(i * 2) : DataResult.error(() -> "neg"),
            i -> i / 2
        );
        out.append(even.parse(JavaOps.INSTANCE, 5).getOrThrow()).append(',');
        out.append(even.parse(JavaOps.INSTANCE, -1).isError()).append(',');
        out.append(even.encodeStart(JavaOps.INSTANCE, 10).getOrThrow()).append(',');
        Codec<Integer> plusOne = Codec.INT.flatComapMap(
            i -> i + 1,
            i -> i > 0 ? DataResult.success(i - 1) : DataResult.error(() -> "zero")
        );
        out.append(plusOne.parse(JavaOps.INSTANCE, 4).getOrThrow()).append(',');
        out.append(plusOne.encodeStart(JavaOps.INSTANCE, 5).getOrThrow()).append(',');
        out.append(plusOne.encodeStart(JavaOps.INSTANCE, 0).isError()).append(',');
        Codec<Integer> flat = Codec.INT.flatXmap(
            i -> i > 0 ? DataResult.success(i * 10) : DataResult.error(() -> "neg"),
            i -> i > 0 ? DataResult.success(i / 10) : DataResult.error(() -> "neg")
        );
        out.append(flat.parse(JavaOps.INSTANCE, 3).getOrThrow()).append(',');
        out.append(flat.encodeStart(JavaOps.INSTANCE, 30).getOrThrow()).append(',');
        Codec<Integer> validated = Codec.INT.validate(i -> i < 100 ? DataResult.success(i) : DataResult.error(() -> "big"));
        out.append(validated.parse(JavaOps.INSTANCE, 50).getOrThrow()).append(',');
        out.append(validated.parse(JavaOps.INSTANCE, 500).isError()).append(',');
        Codec<Integer> alt = even.withAlternative(Codec.INT.xmap(i -> i + 100, i -> i - 100));
        out.append(alt.parse(JavaOps.INSTANCE, 5).getOrThrow()).append(',');
        out.append(alt.parse(JavaOps.INSTANCE, -1).getOrThrow()).append(',');
        Codec<Integer> altMap = Codec.withAlternative(even, Codec.INT.xmap(i -> i + 200, i -> i - 200), i -> i);
        out.append(altMap.parse(JavaOps.INSTANCE, -1).getOrThrow()).append(',');
        out.append(Codec.INT.orElse(8).parse(JavaOps.INSTANCE, "nope").getOrThrow()).append(',');
        out.append(Codec.INT.orElseGet(() -> 9).parse(JavaOps.INSTANCE, "nope").getOrThrow()).append(',');
        out.append(Codec.INT.fieldOf("missing").orElse(10).codec().parse(JavaOps.INSTANCE, new LinkedHashMap<String, Object>()).getOrThrow()).append(';');

        out.append("types=");
        out.append(Codec.pair(Codec.STRING, Codec.STRING).parse(JavaOps.INSTANCE, "same").isError()).append(',');
        out.append(Codec.pair(Codec.STRING, Codec.STRING).encodeStart(JavaOps.INSTANCE, Pair.of("a", "b")).isError()).append(',');
        out.append(Codec.xor(Codec.INT, Codec.STRING).parse(JavaOps.INSTANCE, 5).getOrThrow()).append(',');
        out.append(Codec.xor(Codec.INT, Codec.STRING).parse(JavaOps.INSTANCE, "x").getOrThrow()).append(',');
        out.append(Codec.xor(Codec.INT, Codec.STRING).parse(JavaOps.INSTANCE, true).isError()).append(',');
        out.append(Codec.xor(Codec.STRING, Codec.STRING).parse(JavaOps.INSTANCE, "x").isError()).append(',');
        out.append(Codec.either(Codec.INT, Codec.STRING).parse(JavaOps.INSTANCE, 5).getOrThrow()).append(',');
        out.append(Codec.either(Codec.INT, Codec.STRING).parse(JavaOps.INSTANCE, "x").getOrThrow()).append(',');
        out.append(Codec.either(Codec.INT, Codec.STRING).encodeStart(JavaOps.INSTANCE, Either.left(5)).getOrThrow()).append(',');
        out.append(Codec.either(Codec.INT, Codec.STRING).encodeStart(JavaOps.INSTANCE, Either.right("y")).getOrThrow()).append(',');
        out.append(Codec.INT.listOf(2, 3).parse(JavaOps.INSTANCE, Arrays.asList(1, 2)).getOrThrow()).append(',');
        out.append(Codec.INT.listOf(2, 3).parse(JavaOps.INSTANCE, Arrays.asList(1)).isError()).append(',');
        out.append(Codec.list(Codec.INT).parse(JavaOps.INSTANCE, Arrays.asList(3, 4)).getOrThrow()).append(',');
        out.append(Codec.string(1, 3).parse(JavaOps.INSTANCE, "ab").getOrThrow()).append(',');
        out.append(Codec.string(1, 3).parse(JavaOps.INSTANCE, "abcd").isError()).append(',');
        out.append(Codec.sizeLimitedString(2).parse(JavaOps.INSTANCE, "xy").getOrThrow()).append(',');
        out.append(Codec.sizeLimitedString(2).parse(JavaOps.INSTANCE, "xyz").isError()).append(',');
        out.append(Codec.intRange(1, 10).parse(JavaOps.INSTANCE, 5).getOrThrow()).append(',');
        out.append(Codec.intRange(1, 10).parse(JavaOps.INSTANCE, 11).isError()).append(',');
        out.append(Codec.floatRange(0f, 1f).parse(JavaOps.INSTANCE, 0.5f).getOrThrow()).append(',');
        out.append(Codec.doubleRange(0d, 1d).parse(JavaOps.INSTANCE, 0.25d).getOrThrow()).append(',');
        out.append(Codec.lazyInitialized(() -> Codec.INT).parse(JavaOps.INSTANCE, 6).getOrThrow()).append(',');
        out.append(Codec.stringResolver(Object::toString, s -> Integer.valueOf(s)).parse(JavaOps.INSTANCE, "12").getOrThrow()).append(',');
        out.append(Codec.stringResolver(Object::toString, s -> Integer.valueOf(s)).encodeStart(JavaOps.INSTANCE, 13).getOrThrow()).append(',');
        out.append(Codec.of(Codec.INT, Codec.INT).parse(JavaOps.INSTANCE, 3).getOrThrow()).append(',');
        out.append(Codec.of(Codec.INT, Codec.INT).encodeStart(JavaOps.INSTANCE, 4).getOrThrow()).append(';');

        out.append("mapcodecs=");
        LinkedHashMap<String, Object> map2 = new LinkedHashMap<>();
        map2.put("a", 1);
        map2.put("b", "x");
        MapCodec<Pair<Integer, String>> pairMap = Codec.mapPair(Codec.INT.fieldOf("a"), Codec.STRING.fieldOf("b"));
        out.append(pairMap.codec().parse(JavaOps.INSTANCE, map2).getOrThrow()).append(',');
        Pair<Integer, String> mp = pairMap.codec().parse(JavaOps.INSTANCE, map2).getOrThrow();
        out.append(pairMap.codec().encodeStart(JavaOps.INSTANCE, mp).getOrThrow()).append(',');
        out.append(Codec.mapEither(Codec.INT.fieldOf("a"), Codec.STRING.fieldOf("b")).codec().parse(JavaOps.INSTANCE, map2).getOrThrow()).append(',');
        out.append(Codec.INT.fieldOf("missing").orElse(7).codec().parse(JavaOps.INSTANCE, new LinkedHashMap<String, Object>()).getOrThrow()).append(',');
        out.append(Codec.INT.fieldOf("missing").orElseGet(() -> 8).codec().parse(JavaOps.INSTANCE, new LinkedHashMap<String, Object>()).getOrThrow()).append(',');
        out.append(Codec.INT.fieldOf("a").orElse(9).codec().parse(JavaOps.INSTANCE, map2).getOrThrow()).append(',');
        out.append(MapCodec.unit(5).codec().parse(JavaOps.INSTANCE, new LinkedHashMap<String, Object>()).getOrThrow()).append(',');
        out.append(MapCodec.unitCodec(6).parse(JavaOps.INSTANCE, new LinkedHashMap<String, Object>()).getOrThrow()).append(',');
        out.append(MapCodec.unitCodec(6).encodeStart(JavaOps.INSTANCE, 6).getOrThrow()).append(',');
        out.append(Codec.INT.fieldOf("a").xmap(i -> i * 2, i -> i / 2).codec().parse(JavaOps.INSTANCE, map2).getOrThrow()).append(',');
        out.append(Codec.INT.fieldOf("a").validate(i -> i > 0 ? DataResult.success(i) : DataResult.error(() -> "neg")).codec().parse(JavaOps.INSTANCE, map2).getOrThrow()).append(',');
        out.append(Codec.INT.fieldOf("a").keys(JavaOps.INSTANCE).toArray().length).append(',');
        out.append(Codec.mapPair(Codec.INT.fieldOf("a"), Codec.STRING.fieldOf("b")).keys(JavaOps.INSTANCE).toArray().length).append(';');

        out.append("maps=");
        LinkedHashMap<String, Integer> rawMap = new LinkedHashMap<>();
        rawMap.put("k1", 1);
        rawMap.put("k2", 2);
        Codec<Map<String, Integer>> unbounded = Codec.unboundedMap(Codec.STRING, Codec.INT);
        out.append(unbounded.parse(JavaOps.INSTANCE, rawMap).getOrThrow()).append(',');
        out.append(unbounded.encodeStart(JavaOps.INSTANCE, rawMap).getOrThrow()).append(',');
        Codec<Map<String, Object>> dispatchedMap = Codec.dispatchedMap(Codec.STRING, k -> k.equals("k1") ? Codec.INT : Codec.STRING);
        LinkedHashMap<String, Object> dispatchInput = new LinkedHashMap<>();
        dispatchInput.put("k1", 5);
        dispatchInput.put("k2", "v");
        out.append(dispatchedMap.parse(JavaOps.INSTANCE, dispatchInput).getOrThrow()).append(',');
        out.append(dispatchedMap.encodeStart(JavaOps.INSTANCE, dispatchInput).getOrThrow()).append(',');
        Codec<String> dispatch = Codec.STRING.dispatch("kind", k -> k, k -> Codec.STRING.fieldOf("v"));
        LinkedHashMap<Object, Object> dispatchMap = new LinkedHashMap<>();
        dispatchMap.put("kind", "a");
        dispatchMap.put("v", "z");
        out.append(dispatch.parse(JavaOps.INSTANCE, dispatchMap).getOrThrow()).append(',');
        out.append(dispatch.encodeStart(JavaOps.INSTANCE, "z").getOrThrow()).append(',');
        out.append(Codec.STRING.dispatchMap("kind", k -> k, k -> Codec.STRING.fieldOf("v")).codec().parse(JavaOps.INSTANCE, dispatchMap).getOrThrow()).append(';');

        out.append("dynamic=");
        Dynamic<Object> dyn = new Dynamic<>(JavaOps.INSTANCE, map);
        out.append(dyn.get("name").asString("def")).append(',');
        out.append(dyn.get("missing").asInt(42)).append(',');
        out.append(dyn.get("missing").result().isPresent()).append(',');
        out.append(dyn.get("note").asString("none")).append(',');
        out.append(dyn.asString().isError()).append(',');
        Dynamic<Object> created = dyn.createString("hi");
        out.append(created.asString().getOrThrow()).append(',');
        out.append(created.asInt(3)).append(',');
        out.append(dyn.emptyMap().get("x").asString("d")).append(',');
        Dynamic<Object> updated = dyn.set("count", new Dynamic<>(JavaOps.INSTANCE, 99));
        out.append(updated.get("count").asInt(0)).append(',');
        Dynamic<Object> removed = updated.remove("note");
        out.append(removed.get("note").asString("none")).append(',');
        Dynamic<Object> renamed = removed.renameField("name", "title");
        out.append(renamed.get("title").asString("none")).append(',');
        out.append(dyn.asStream().toArray().length).append(',');
        Dynamic<Object> listDyn = new Dynamic<>(JavaOps.INSTANCE, list);
        out.append(listDyn.asList(d -> d.asInt(0))).append(',');
        out.append(listDyn.asStream().toArray().length).append(',');
        out.append(listDyn.asIntStreamOpt().isError()).append(',');
        out.append(listDyn.asLongStreamOpt().isError()).append(',');
        out.append(dyn.getMapValues().getOrThrow().size()).append(',');
        Dynamic<Object> mapDyn = new Dynamic<>(JavaOps.INSTANCE, map2);
        out.append(mapDyn.asMap(d -> d.asString("k"), d -> d.asInt(0))).append(',');
        out.append(mapDyn.asMapOpt().getOrThrow().toArray().length).append(',');
        OptionalDynamic<Object> od = new OptionalDynamic<>(JavaOps.INSTANCE, DataResult.success(new Dynamic<>(JavaOps.INSTANCE, "str")));
        out.append(od.asString().getOrThrow()).append(',');
        out.append(od.get().getOrThrow().asString().getOrThrow()).append(',');
        out.append(od.map(d -> d.asString().getOrThrow().length()).getOrThrow()).append(',');
        out.append(od.flatMap(d -> DataResult.success(7)).getOrThrow()).append(',');
        out.append(od.result().isPresent()).append(',');
        out.append(dyn.get("name").get().getOrThrow().asString().getOrThrow()).append(';');

        out.append("more=");
        LinkedHashMap<String, Object> jmap = new LinkedHashMap<>();
        jmap.put("a", 1);
        out.append(JavaOps.INSTANCE.set(jmap, "b", 2)).append(',');
        out.append(JavaOps.INSTANCE.update(jmap, "a", v -> ((Integer) v) + 5)).append(',');
        out.append(JavaOps.INSTANCE.update(jmap, "missing", v -> 9)).append(',');
        java.util.function.Function<Integer, DataResult<Object>> enc = JavaOps.INSTANCE.withEncoder(Codec.INT);
        out.append(enc.apply(5).getOrThrow()).append(',');
        java.util.function.Function<Object, DataResult<Pair<Integer, Object>>> dec = JavaOps.INSTANCE.withDecoder(Codec.INT);
        out.append(dec.apply(7).getOrThrow()).append(',');
        java.util.function.Function<Object, DataResult<Integer>> parser = JavaOps.INSTANCE.withParser(Codec.INT);
        out.append(parser.apply(8).getOrThrow()).append(',');
        Dynamic<Object> dynDec = new Dynamic<>(JavaOps.INSTANCE, 9);
        out.append(dynDec.decode(Codec.INT).getOrThrow()).append(',');
        out.append(dynDec.read(Codec.INT).getOrThrow()).append(',');
        Dynamic<Object> dynList = new Dynamic<>(JavaOps.INSTANCE, Arrays.asList(1, 2));
        out.append(dynList.readList(Codec.INT).getOrThrow()).append(',');
        Dynamic<Object> dynMap = new Dynamic<>(JavaOps.INSTANCE, jmap);
        out.append(dynMap.readMap(Codec.STRING, Codec.INT).getOrThrow()).append(',');
        Dynamic<Object> target = new Dynamic<>(JavaOps.INSTANCE, new LinkedHashMap<String, Object>());
        Dynamic<?> copied = Dynamic.copyField(dynMap, "a", target, "x");
        out.append(copied.get("x").asInt(0)).append(',');
        Dynamic<?> fixed = Dynamic.copyAndFixField(dynMap, "a", target, "y", d -> new Dynamic<>(JavaOps.INSTANCE, d.asInt(0) + 1));
        out.append(fixed.get("y").asInt(0)).append(',');
        out.append(dynMap.toString()).append(',');
        out.append(dynMap.equals(new Dynamic<>(JavaOps.INSTANCE, jmap))).append(',');
        Pair<String, Integer> pp = Pair.of("a", 1);
        out.append(pp.toString()).append(',');
        out.append(pp.swap().toString()).append(',');
        out.append(pp.mapFirst(s -> s + "!").toString()).append(',');
        out.append(pp.mapSecond(i -> i + 1).toString()).append(',');
        out.append(pp.equals(Pair.of("a", 1))).append(',');
        out.append(Either.left(1).toString()).append(',');
        out.append(Either.right("x").toString()).append(',');
        Object eitherMapped = Either.left(1).map(l -> l + 1, r -> 0);
        out.append(eitherMapped).append(',');
        Object eitherBoth = Either.left(1).mapBoth(l -> l + 2, r -> r);
        out.append(eitherBoth).append(',');
        out.append(Either.right("x").swap().toString()).append(',');
        out.append(Either.left(1).equals(Either.left(1))).append(',');
        LinkedHashMap<Object, Object> omap = new LinkedHashMap<>();
        omap.put("a", 1);
        MapLike<Object> ml = MapLike.forMap(omap, JavaOps.INSTANCE);
        out.append(ml.get("a")).append(',');
        out.append(ml.entries().toArray().length).append(',');
        out.append(MapLike.EMPTY.get("a")).append(',');
        RecordBuilder<Object> rb = JavaOps.INSTANCE.mapBuilder();
        rb.add("a", 1);
        rb.add("b", DataResult.success(2));
        out.append(rb.build(new LinkedHashMap<String, Object>()).getOrThrow()).append(',');
        ListBuilder<Object> lb = JavaOps.INSTANCE.listBuilder();
        lb.add(1);
        lb.add(DataResult.success(2));
        lb.add(3, Codec.INT);
        out.append(lb.build(new ArrayList<Object>()).getOrThrow()).append(',');
        RecordBuilder<Object> rbErr = JavaOps.INSTANCE.mapBuilder();
        rbErr.add("a", DataResult.error(() -> "bad"));
        out.append(rbErr.build(new LinkedHashMap<String, Object>()).isError()).append(',');
        Keyable keys = Keyable.forStrings(() -> java.util.stream.Stream.of("a", "b"));
        SimpleMapCodec<String, Integer> simple = Codec.simpleMap(Codec.STRING, Codec.INT, keys);
        LinkedHashMap<String, Integer> smap = new LinkedHashMap<>();
        smap.put("a", 1);
        out.append(simple.codec().parse(JavaOps.INSTANCE, smap).getOrThrow()).append(',');
        out.append(simple.codec().encodeStart(JavaOps.INSTANCE, smap).getOrThrow()).append(',');
        out.append(simple.keys(JavaOps.INSTANCE).toArray().length).append(',');
        MapCodec<Integer> depBase = Codec.INT.fieldOf("a");
        MapCodec<Integer> dependent = depBase.dependent(Codec.INT.fieldOf("b"), v -> Pair.of(v + 1, Codec.INT.fieldOf("c")), (a, e) -> a + e);
        LinkedHashMap<String, Object> dmap = new LinkedHashMap<>();
        dmap.put("a", 2);
        dmap.put("c", 5);
        out.append(dependent.codec().parse(JavaOps.INSTANCE, dmap).getOrThrow()).append(',');
        out.append(dependent.codec().encodeStart(JavaOps.INSTANCE, 2).getOrThrow()).append(',');
        Codec<String> partialCodec = Codec.STRING.partialDispatch("kind", v -> DataResult.success(v), k -> DataResult.success(Codec.STRING.fieldOf("v")));
        LinkedHashMap<String, Object> pmap = new LinkedHashMap<>();
        pmap.put("kind", "k");
        pmap.put("v", "z");
        out.append(partialCodec.parse(JavaOps.INSTANCE, pmap).getOrThrow()).append(',');
        out.append(partialCodec.encodeStart(JavaOps.INSTANCE, "z").getOrThrow()).append(';');

        return out.toString();
    }

    static class Either {
        static <L, R> com.mojang.datafixers.util.Either<L, R> left(L value) { return com.mojang.datafixers.util.Either.left(value); }
        static <L, R> com.mojang.datafixers.util.Either<L, R> right(R value) { return com.mojang.datafixers.util.Either.right(value); }
    }
}
