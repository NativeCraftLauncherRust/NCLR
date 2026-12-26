import com.google.gson.*;
import com.google.gson.annotations.*;
import com.google.gson.reflect.*;
import com.google.gson.stream.*;
import java.io.*;
import java.lang.reflect.Type;
import java.util.*;

public class GsonGuest {
    public static class Item {
        @SerializedName(value = "item_name", alternate = {"name", "title"})
        public String name;
        public int count;
        @Expose(serialize = true, deserialize = true)
        public String exposed;
        @Expose(serialize = false)
        public String hidden;
        @Since(1.0)
        public String since;
        @Until(2.0)
        public String until;
        public List<String> tags;
        public Map<String, Integer> scores;
        public Item() {}
        public Item(String name, int count) { this.name = name; this.count = count; }
    }

    public static class Box<T> {
        public T value;
        public List<T> list;
        public Box() {}
    }

    public static class Custom {
        public String value;
        public Custom() {}
        public Custom(String v) { value = v; }
    }

    public static class CustomAdapter extends TypeAdapter<Custom> {
        public void write(JsonWriter out, Custom value) throws IOException {
            if (value == null) { out.nullValue(); return; }
            out.beginObject();
            out.name("custom").value(value.value);
            out.endObject();
        }
        public Custom read(JsonReader in) throws IOException {
            in.beginObject();
            in.nextName();
            String v = in.nextString();
            in.endObject();
            return new Custom(v);
        }
    }

    public static class CustomFactory implements TypeAdapterFactory {
        @SuppressWarnings("unchecked")
        public <T> TypeAdapter<T> create(Gson gson, TypeToken<T> type) {
            if (type.getRawType() == Custom.class) {
                return (TypeAdapter<T>) new CustomAdapter();
            }
            return null;
        }
    }

    public static class CustomSerializer implements JsonSerializer<Custom> {
        public JsonElement serialize(Custom src, Type typeOfSrc, JsonSerializationContext context) {
            JsonObject o = new JsonObject();
            o.addProperty("ser", src.value);
            return o;
        }
    }

    public static class CustomDeserializer implements JsonDeserializer<Custom> {
        public Custom deserialize(JsonElement json, Type typeOfT, JsonDeserializationContext context) throws JsonParseException {
            return new Custom(json.getAsJsonObject().get("ser").getAsString());
        }
    }

    public static class CustomCreator implements InstanceCreator<Custom> {
        public Custom createInstance(Type type) { return new Custom("created"); }
    }

    public static class Naming implements FieldNamingStrategy {
        public String translateName(java.lang.reflect.Field f) { return "x_" + f.getName(); }
    }

    public static class SkipCount implements ExclusionStrategy {
        public boolean shouldSkipField(FieldAttributes f) { return f.getName().equals("count"); }
        public boolean shouldSkipClass(Class<?> clazz) { return false; }
    }

    public static class AnnotatedAdapter extends TypeAdapter<Annotated> {
        public void write(JsonWriter out, Annotated value) throws IOException {
            if (value == null) { out.nullValue(); return; }
            out.beginObject();
            out.name("custom").value(value.value);
            out.endObject();
        }
        public Annotated read(JsonReader in) throws IOException {
            in.beginObject();
            in.nextName();
            String v = in.nextString();
            in.endObject();
            return new Annotated(v);
        }
    }

    @JsonAdapter(AnnotatedAdapter.class)
    public static class Annotated {
        public String value;
        public Annotated() {}
        public Annotated(String v) { value = v; }
    }

    public static class ContextSerializer implements JsonSerializer<Custom> {
        public JsonElement serialize(Custom src, Type typeOfSrc, JsonSerializationContext context) {
            JsonObject o = new JsonObject();
            o.add("wrapped", context.serialize(src.value + "!"));
            return o;
        }
    }

    public static class ContextDeserializer implements JsonDeserializer<Custom> {
        public Custom deserialize(JsonElement json, Type typeOfT, JsonDeserializationContext context) throws JsonParseException {
            String inner = context.deserialize(json.getAsJsonObject().get("wrapped"), String.class);
            return new Custom(inner + "?");
        }
    }

    public static class HierarchyAdapter extends TypeAdapter<Custom> {
        public void write(JsonWriter out, Custom value) throws IOException {
            if (value == null) { out.nullValue(); return; }
            out.value("h:" + value.value);
        }
        public Custom read(JsonReader in) throws IOException {
            String s = in.nextString();
            return new Custom(s.substring(2));
        }
    }

    public static String treeAndStream() throws Exception {
        JsonObject o = new JsonObject();
        o.addProperty("a", 1);
        JsonArray arr = new JsonArray();
        arr.add("x");
        arr.add(2);
        arr.add(true);
        o.add("arr", arr);
        String tree = o.toString();
        JsonElement parsed = JsonParser.parseString("{\"k\":[1,2,{\"z\":null}]}");
        String s = parsed.getAsJsonObject().getAsJsonArray("k").get(2).getAsJsonObject().get("z").toString();
        StringWriter sw = new StringWriter();
        JsonWriter w = new JsonWriter(sw);
        w.beginObject();
        w.name("n").value(3);
        w.name("s").value("a<b");
        w.name("arr").beginArray().value(1).value(2).endArray();
        w.endObject();
        w.close();
        String writerOut = sw.toString();
        JsonReader r = new JsonReader(new StringReader("{\"a\":1,\"b\":[true,null,\"x\"]}"));
        r.beginObject();
        String n1 = r.nextName();
        int v1 = r.nextInt();
        String n2 = r.nextName();
        r.beginArray();
        boolean b = r.nextBoolean();
        r.nextNull();
        String x = r.nextString();
        String path = r.getPath();
        r.endArray();
        r.endObject();
        JsonStreamParser stream = new JsonStreamParser("{\"a\":1} {\"b\":2}");
        int streamCount = 0;
        while (stream.hasNext()) { stream.next(); streamCount++; }
        return tree + "|" + s + "|" + writerOut + "|" + n1 + v1 + n2 + b + x + path + "|" + streamCount;
    }

    public static String builderAndReflection() {
        Gson g = new GsonBuilder().setPrettyPrinting().serializeNulls().disableHtmlEscaping()
                .setFieldNamingPolicy(FieldNamingPolicy.LOWER_CASE_WITH_UNDERSCORES).create();
        Item item = new Item("abc", 5);
        item.exposed = "e";
        item.hidden = "h";
        item.tags = Arrays.asList("t1", "t2");
        item.scores = new LinkedHashMap<>();
        item.scores.put("a", 1);
        String json = g.toJson(item);
        Item back = g.fromJson(json, Item.class);
        Gson g2 = new GsonBuilder().excludeFieldsWithoutExposeAnnotation().setVersion(1.5).create();
        String json2 = g2.toJson(item);
        Item back2 = g2.fromJson("{\"exposed\":\"e2\",\"hidden\":\"h2\",\"since\":\"s2\",\"until\":\"u2\"}", Item.class);
        return json + "|" + back.name + ":" + back.count + ":" + back.exposed + ":" + back.hidden + ":" + back.tags + ":" + back.scores
                + "|" + json2 + "|" + back2.exposed + ":" + back2.hidden + ":" + back2.since + ":" + back2.until;
    }

    public static String customAdapters() {
        Gson g = new GsonBuilder().registerTypeAdapter(Custom.class, new CustomAdapter()).create();
        String a = g.toJson(new Custom("v1"));
        Custom c = g.fromJson("{\"custom\":\"v2\"}", Custom.class);
        Gson g2 = new GsonBuilder().registerTypeAdapter(Custom.class, new CustomSerializer())
                .registerTypeAdapter(Custom.class, new CustomDeserializer()).create();
        String b = g2.toJson(new Custom("v3"));
        Custom c2 = g2.fromJson("{\"ser\":\"v4\"}", Custom.class);
        Gson g3 = new GsonBuilder().registerTypeAdapterFactory(new CustomFactory()).create();
        String d = g3.toJson(new Custom("v5"));
        Gson g4 = new GsonBuilder().registerTypeAdapter(Custom.class, new CustomCreator()).create();
        Custom c3 = g4.fromJson("{}", Custom.class);
        Gson g5 = new GsonBuilder().setFieldNamingStrategy(new Naming())
                .addSerializationExclusionStrategy(new SkipCount()).create();
        Item item = new Item("n", 9);
        item.exposed = "e";
        String e = g5.toJson(item);
        Gson g6 = new GsonBuilder().registerTypeAdapter(Custom.class, new CustomAdapter().nullSafe()).create();
        String f = g6.toJson(null);
        Custom c4 = g6.fromJson("null", Custom.class);
        Gson g7 = new GsonBuilder().registerTypeHierarchyAdapter(Custom.class, new HierarchyAdapter()).create();
        String h = g7.toJson(new Custom("v6"));
        Custom c5 = g7.fromJson("\"h:v7\"", Custom.class);
        Gson g8 = new GsonBuilder().registerTypeAdapter(Custom.class, new ContextSerializer())
                .registerTypeAdapter(Custom.class, new ContextDeserializer()).create();
        String i = g8.toJson(new Custom("v8"));
        Custom c6 = g8.fromJson("{\"wrapped\":\"v9\"}", Custom.class);
        return a + "|" + c.value + "|" + b + "|" + c2.value + "|" + d + "|" + c3.value + "|" + e + "|" + f + "|" + (c4 == null)
                + "|" + h + "|" + c5.value + "|" + i + "|" + c6.value;
    }

    public static String genericsAndAnnotations() {
        Type t = new TypeToken<Box<String>>() {}.getType();
        Gson g = new Gson();
        Box<String> box = new Box<>();
        box.value = "hello";
        box.list = Arrays.asList("a", "b");
        String json = g.toJson(box, t);
        Box<String> back = g.fromJson(json, t);
        String ann = g.toJson(new Annotated("ann"));
        Annotated annBack = g.fromJson("{\"custom\":\"ann2\"}", Annotated.class);
        Type listType = TypeToken.getParameterized(List.class, String.class).getType();
        List<String> list = g.fromJson("[\"x\",\"y\"]", listType);
        TypeToken<?> token = TypeToken.get(t);
        return json + "|" + back.value + ":" + back.list + "|" + ann + "|" + annBack.value + "|" + list
                + "|" + token.getRawType().getSimpleName() + ":" + token.getType().getTypeName();
    }

    public static String builderOptions() throws Exception {
        Gson g = new GsonBuilder().setDateFormat("yyyy-MM-dd").create();
        Date date = new Date(0);
        String dateJson = g.toJson(date);
        Date dateBack = g.fromJson("\"1970-01-01\"", Date.class);
        Gson gLong = new GsonBuilder().setLongSerializationPolicy(LongSerializationPolicy.STRING).create();
        String longJson = gLong.toJson(Long.valueOf(1234567890123L));
        Gson gSpecial = new GsonBuilder().serializeSpecialFloatingPointValues().create();
        String special = gSpecial.toJson(Double.NaN);
        Gson gNonExec = new GsonBuilder().generateNonExecutableJson().create();
        String nonExec = gNonExec.toJson("x");
        Gson gHtml = new GsonBuilder().disableHtmlEscaping().create();
        String html = gHtml.toJson("<a>");
        Gson gPretty = new GsonBuilder().setFormattingStyle(FormattingStyle.PRETTY).create();
        String pretty = gPretty.toJson(Arrays.asList(1, 2));
        Gson gMods = new GsonBuilder().excludeFieldsWithModifiers(java.lang.reflect.Modifier.STATIC, java.lang.reflect.Modifier.TRANSIENT).create();
        Item item = new Item("m", 1);
        item.exposed = "e";
        String mods = gMods.toJson(item);
        Gson gNum = new GsonBuilder().setObjectToNumberStrategy(ToNumberPolicy.LONG_OR_DOUBLE).create();
        Object num = gNum.fromJson("{\"a\":1,\"b\":1.5}", Object.class);
        Gson gStrict = new GsonBuilder().setStrictness(Strictness.STRICT).create();
        String strictErr = "ok";
        try { gStrict.fromJson("{a:1}", Map.class); } catch (Throwable t) { strictErr = t.getClass().getSimpleName(); }
        Gson gDefault = new Gson();
        String defaultLenient = gDefault.fromJson("{a:1}", Map.class).toString();
        StringWriter sw = new StringWriter();
        JsonWriter jw = gDefault.newJsonWriter(sw);
        jw.beginObject(); jw.name("a").value(1); jw.endObject(); jw.close();
        String newWriter = sw.toString();
        JsonReader jr = gDefault.newJsonReader(new StringReader("{\"a\":1}"));
        jr.beginObject(); jr.nextName(); int jrValue = jr.nextInt(); jr.endObject();
        StringWriter sw2 = new StringWriter();
        JsonWriter jw2 = new JsonWriter(sw2);
        jw2.setFormattingStyle(FormattingStyle.PRETTY);
        jw2.beginArray(); jw2.value(1); jw2.endArray(); jw2.close();
        String styleWriter = sw2.toString();
        StringBuilder appendable = new StringBuilder();
        gDefault.toJson(Arrays.asList("a"), appendable);
        StringWriter sw3 = new StringWriter();
        JsonWriter jw3 = new JsonWriter(sw3);
        gDefault.toJson(Arrays.asList("b"), List.class, jw3);
        jw3.close();
        String writerTarget = sw3.toString();
        Item item2 = gDefault.fromJson(new StringReader("{\"item_name\":\"r\"}"), Item.class);
        Item item3 = gDefault.fromJson(new JsonReader(new StringReader("{\"item_name\":\"j\"}")), Item.class);
        Item item4 = gDefault.fromJson(JsonParser.parseString("{\"item_name\":\"e\"}"), Item.class);
        JsonElement tree = gDefault.toJsonTree(item2);
        String treeName = tree.getAsJsonObject().get("item_name").getAsString();
        TypeAdapter<String> adapter = gDefault.getAdapter(String.class);
        String adapterJson = adapter.toJson("ad");
        String adapterBack = adapter.fromJson("\"ab\"");
        String adapterTree = adapter.toJsonTree("at").getAsString();
        String adapterNull = adapter.nullSafe().toJson(null);
        TypeAdapterFactory skip = new TypeAdapterFactory() {
            public <T> TypeAdapter<T> create(Gson gson, TypeToken<T> type) { return null; }
        };
        String delegate = gDefault.getDelegateAdapter(skip, TypeToken.get(String.class)).toJson("dg");
        return dateJson + "|" + (dateBack != null) + "|" + longJson + "|" + special + "|" + nonExec + "|" + html
                + "|" + pretty + "|" + mods + "|" + num + "|" + strictErr + "|" + defaultLenient + "|" + newWriter
                + "|" + jrValue + "|" + styleWriter + "|" + appendable + "|" + writerTarget + "|" + item2.name
                + "|" + item3.name + "|" + item4.name + "|" + treeName + "|" + adapterJson + "|" + adapterBack
                + "|" + adapterTree + "|" + adapterNull + "|" + delegate;
    }

    public static String limits() {
        Gson g = new Gson();
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 40; i++) sb.append('[');
        for (int i = 0; i < 40; i++) sb.append(']');
        String deep = sb.toString();
        String deepErr = "ok";
        try { g.fromJson(deep, Object.class); } catch (Throwable t) { deepErr = t.getClass().getSimpleName(); }
        StringBuilder big = new StringBuilder();
        big.append('"');
        for (int i = 0; i < 300000; i++) big.append('a');
        big.append('"');
        String bigJson = big.toString();
        String bigErr = "ok";
        try { g.fromJson(bigJson, String.class); } catch (Throwable t) { bigErr = t.getClass().getSimpleName(); }
        StringBuilder bigValue = new StringBuilder();
        for (int i = 0; i < 300000; i++) bigValue.append('a');
        String outErr = "ok";
        try { g.toJson(bigValue.toString()); } catch (Throwable t) { outErr = t.getClass().getSimpleName(); }
        String parserDepthErr = "ok";
        try { JsonParser.parseString(deep); } catch (Throwable t) { parserDepthErr = t.getClass().getSimpleName(); }
        String writerDepthErr = "ok";
        try {
            StringWriter sw = new StringWriter();
            JsonWriter jw = new JsonWriter(sw);
            for (int i = 0; i < 40; i++) jw.beginArray();
        } catch (Throwable t) { writerDepthErr = t.getClass().getSimpleName(); }
        String elementDepthErr = "ok";
        try {
            JsonArray root = new JsonArray();
            JsonArray cur = root;
            for (int i = 0; i < 40; i++) { JsonArray next = new JsonArray(); cur.add(next); cur = next; }
            root.toString();
        } catch (Throwable t) { elementDepthErr = t.getClass().getSimpleName(); }
        StringBuilder tokens = new StringBuilder();
        tokens.append('[');
        for (int i = 0; i < 70000; i++) { if (i > 0) tokens.append(','); tokens.append('0'); }
        tokens.append(']');
        String tokenErr = "ok";
        try { JsonParser.parseString(tokens.toString()); } catch (Throwable t) { tokenErr = t.getClass().getSimpleName(); }
        String readerBigErr = "ok";
        try {
            JsonReader jr = new JsonReader(new StringReader(bigJson));
            jr.nextString();
        } catch (Throwable t) { readerBigErr = t.getClass().getSimpleName(); }
        return deepErr + "|" + bigErr + "|" + outErr + "|" + parserDepthErr + "|" + writerDepthErr + "|" + elementDepthErr + "|" + tokenErr + "|" + readerBigErr;
    }


    public enum Color { RED, GREEN }

    public static class Key {
        public String v;
        public Key() {}
        public Key(String v) { this.v = v; }
        public String toString() { return "TS:" + v; }
    }

    public static class KeyAdapter extends TypeAdapter<Key> {
        public void write(JsonWriter out, Key k) throws IOException { out.value("AD:" + k.v); }
        public Key read(JsonReader in) throws IOException { return new Key(in.nextString()); }
    }

    public static class GenericBase<T> {
        public T base;
    }

    public static class GenericChild extends GenericBase<String> {
        public List<Integer> nums;
        public Map<String, List<String>> nested;
    }

    public static String mapAndComplexKeys() {
        Gson g = new Gson();
        Map<String, Integer> m = new LinkedHashMap<>();
        m.put("a", 1);
        m.put("b", 2);
        String s1 = g.toJson(m);
        Map<Integer, String> m2 = new LinkedHashMap<>();
        m2.put(1, "x");
        m2.put(2, "y");
        String s2 = g.toJson(m2);
        Map<Key, String> m3 = new LinkedHashMap<>();
        m3.put(new Key("k"), "v");
        Gson g2 = new GsonBuilder().registerTypeAdapter(Key.class, new KeyAdapter()).create();
        String s3 = g2.toJson(m3);
        Map<Key, String> back3 = g2.fromJson(s3, new TypeToken<Map<Key, String>>() {}.getType());
        String k3 = back3.keySet().iterator().next().v;
        Gson g3 = new GsonBuilder().enableComplexMapKeySerialization().registerTypeAdapter(Key.class, new KeyAdapter()).create();
        String s4 = g3.toJson(m3);
        Map<Key, String> back4 = g3.fromJson(s4, new TypeToken<Map<Key, String>>() {}.getType());
        String k4 = back4.keySet().iterator().next().v;
        Gson g4 = new GsonBuilder().enableComplexMapKeySerialization().create();
        String s5 = g4.toJson(m);
        Map<Key, String> m5 = new LinkedHashMap<>();
        m5.put(new Key("o"), "v");
        String s6 = g4.toJson(m5);
        return s1 + "|" + s2 + "|" + s3 + "|" + k3 + "|" + s4 + "|" + k4 + "|" + s5 + "|" + s6;
    }

    public static String treeApis() {
        JsonObject o = new JsonObject();
        o.addProperty("s", "x");
        o.addProperty("i", 1);
        o.addProperty("b", true);
        o.addProperty("n", (Number) null);
        JsonArray a = new JsonArray();
        a.add(1);
        a.add("two");
        a.add(JsonNull.INSTANCE);
        o.add("a", a);
        String s1 = o.get("s").getAsString();
        int i1 = o.get("i").getAsInt();
        boolean b1 = o.get("b").getAsBoolean();
        boolean n1 = o.get("n").isJsonNull();
        JsonArray a2 = o.getAsJsonArray("a");
        int size = a2.size();
        String a1 = a2.get(1).getAsString();
        boolean a2null = a2.get(2).isJsonNull();
        JsonObject copy = o.deepCopy();
        boolean eq = copy.equals(o);
        boolean has = o.has("s");
        o.remove("b");
        boolean hasAfter = o.has("b");
        String keys = o.keySet().toString();
        String entries = o.entrySet().toString();
        String asMap = o.asMap().toString();
        JsonPrimitive p = new JsonPrimitive("123");
        int pi = p.getAsInt();
        long pl = p.getAsLong();
        double pd = p.getAsDouble();
        boolean pn = p.isNumber();
        boolean ps = p.isString();
        boolean pb = p.isBoolean();
        JsonPrimitive p2 = new JsonPrimitive(1.5);
        double p2d = p2.getAsDouble();
        String p2s = p2.getAsString();
        JsonPrimitive p3 = new JsonPrimitive('c');
        char p3c = p3.getAsCharacter();
        JsonPrimitive p4 = new JsonPrimitive(new java.math.BigDecimal("2.50"));
        java.math.BigDecimal p4bd = p4.getAsBigDecimal();
        JsonNull jn = JsonNull.INSTANCE;
        boolean jneq = jn.equals(JsonNull.INSTANCE);
        String jns = jn.toString();
        JsonElement parsed = JsonParser.parseString("{\"x\":1}");
        JsonObject parsedObj = parsed.getAsJsonObject();
        int px = parsedObj.get("x").getAsInt();
        return s1 + ":" + i1 + ":" + b1 + ":" + n1 + ":" + size + ":" + a1 + ":" + a2null + ":" + eq + ":" + has + ":" + hasAfter
                + ":" + keys + ":" + entries + ":" + asMap + ":" + pi + ":" + pl + ":" + pd + ":" + pn + ":" + ps + ":" + pb
                + ":" + p2d + ":" + p2s + ":" + p3c + ":" + p4bd + ":" + jneq + ":" + jns + ":" + px;
    }

    public static String streamDetails() throws Exception {
        JsonReader r = new JsonReader(new StringReader("{\"a\":1,\"b\":[true,null,\"x\"],\"c\":{\"d\":2}}"));
        r.setLenient(true);
        r.beginObject();
        String p0 = r.getPath();
        String n1 = r.nextName();
        int v1 = r.nextInt();
        String p1 = r.getPath();
        String n2 = r.nextName();
        r.beginArray();
        boolean b = r.nextBoolean();
        r.nextNull();
        String x = r.nextString();
        String p2 = r.getPath();
        r.endArray();
        String p3 = r.getPath();
        String n3 = r.nextName();
        r.beginObject();
        String n4 = r.nextName();
        int v4 = r.nextInt();
        r.endObject();
        String p4 = r.getPath();
        r.endObject();
        String p5 = r.getPath();
        String prev = r.getPreviousPath();
        JsonReader r2 = new JsonReader(new StringReader("[1,2,3]"));
        r2.beginArray();
        int first = r2.nextInt();
        r2.skipValue();
        int last = r2.nextInt();
        r2.endArray();
        JsonReader r3 = new JsonReader(new StringReader("{a:1}"));
        r3.setStrictness(Strictness.STRICT);
        String strictErr = "ok";
        try { r3.beginObject(); r3.nextName(); } catch (Throwable t) { strictErr = t.getClass().getSimpleName(); }
        StringWriter sw = new StringWriter();
        JsonWriter w = new JsonWriter(sw);
        w.setIndent("  ");
        w.beginObject();
        w.name("a").value(1);
        w.name("b").beginArray().value(true).nullValue().value("x<y").endArray();
        w.endObject();
        w.close();
        String pretty = sw.toString();
        StringWriter sw2 = new StringWriter();
        JsonWriter w2 = new JsonWriter(sw2);
        w2.setSerializeNulls(false);
        w2.beginObject();
        w2.name("a").nullValue();
        w2.name("b").value(2);
        w2.endObject();
        w2.close();
        String nulls = sw2.toString();
        StringWriter sw3 = new StringWriter();
        JsonWriter w3 = new JsonWriter(sw3);
        w3.setHtmlSafe(true);
        w3.beginArray();
        w3.value("<&>");
        w3.endArray();
        w3.close();
        String html = sw3.toString();
        StringWriter sw4 = new StringWriter();
        JsonWriter w4 = new JsonWriter(sw4);
        w4.beginArray();
        w4.jsonValue("{\"k\":1}");
        w4.value(new java.math.BigDecimal("1.50"));
        w4.value(new java.math.BigInteger("12345678901234567890"));
        w4.endArray();
        w4.close();
        String raw = sw4.toString();
        return p0 + "|" + n1 + v1 + "|" + p1 + "|" + n2 + b + x + p2 + "|" + p3 + "|" + n3 + n4 + v4 + p4 + "|" + p5 + "|" + prev
                + "|" + first + last + "|" + strictErr + "|" + pretty + "|" + nulls + "|" + html + "|" + raw;
    }

    public static String reflectionAndGenerics() throws Exception {
        TypeToken<?> tt = new TypeToken<List<String>>() {};
        TypeToken<?> arr = TypeToken.getArray(String.class);
        TypeToken<?> param = TypeToken.getParameterized(Map.class, String.class, Integer.class);
        String s1 = tt.getType().getTypeName();
        String s2 = arr.getType().getTypeName();
        String s3 = param.getType().getTypeName();
        boolean assign = new TypeToken<ArrayList<String>>() {}.isAssignableFrom(tt);
        boolean eq = tt.equals(new TypeToken<List<String>>() {});
        String raw = tt.getRawType().getSimpleName();
        Type listType = tt.getType();
        Type arg = ((java.lang.reflect.ParameterizedType) listType).getActualTypeArguments()[0];
        String argName = arg.getTypeName();
        Type comp = ((java.lang.reflect.GenericArrayType) arr.getType()).getGenericComponentType();
        String compName = comp.getTypeName();
        Type wild = new TypeToken<List<? extends Number>>() {}.getType();
        Type wildArg = ((java.lang.reflect.ParameterizedType) wild).getActualTypeArguments()[0];
        String upper = ((java.lang.reflect.WildcardType) wildArg).getUpperBounds()[0].getTypeName();
        Type lowerWild = new TypeToken<List<? super Integer>>() {}.getType();
        Type lowerArg = ((java.lang.reflect.ParameterizedType) lowerWild).getActualTypeArguments()[0];
        String lower = ((java.lang.reflect.WildcardType) lowerArg).getLowerBounds()[0].getTypeName();
        Type superType = GenericChild.class.getGenericSuperclass();
        String superName = superType.getTypeName();
        Type[] ifaces = GenericChild.class.getGenericInterfaces();
        int ifaceCount = ifaces.length;
        java.lang.reflect.Field f = GenericChild.class.getDeclaredField("nums");
        String fieldType = f.getGenericType().getTypeName();
        Gson g = new Gson();
        GenericChild child = new GenericChild();
        child.base = "b";
        child.nums = Arrays.asList(1, 2);
        Map<String, List<String>> nested = new LinkedHashMap<>();
        nested.put("k", Arrays.asList("v1", "v2"));
        child.nested = nested;
        String json = g.toJson(child);
        GenericChild back = g.fromJson(json, GenericChild.class);
        return s1 + "|" + s2 + "|" + s3 + "|" + assign + "|" + eq + "|" + raw + "|" + argName + "|" + compName + "|" + upper
                + "|" + lower + "|" + superName + "|" + ifaceCount + "|" + fieldType + "|" + json + "|" + back.base + ":" + back.nums + ":" + back.nested;
    }

    public static String builtinTypes() throws Exception {
        Gson g = new Gson();
        String s1 = g.toJson(new java.math.BigDecimal("1.50"));
        String s2 = g.toJson(new java.math.BigInteger("12345678901234567890"));
        String s3 = g.toJson(new com.google.gson.internal.LazilyParsedNumber("42"));
        java.math.BigDecimal bd = g.fromJson("1.50", java.math.BigDecimal.class);
        java.math.BigInteger bi = g.fromJson("12345678901234567890", java.math.BigInteger.class);
        String uuid = "123e4567-e89b-12d3-a456-426614174000";
        String s4 = g.toJson(java.util.UUID.fromString(uuid));
        java.util.UUID u = g.fromJson("\"" + uuid + "\"", java.util.UUID.class);
        String s5 = g.toJson(new java.net.URI("https://example.com/a?b=1"));
        String s6 = g.toJson(new java.net.URL("https://example.com/a"));
        String s7 = g.toJson(Locale.US);
        String s8 = g.toJson(new StringBuilder("sb"));
        String s9 = g.toJson(new StringBuffer("buf"));
        String s10 = "ok";
        try { g.toJson(String.class); } catch (Throwable t) { s10 = t.getClass().getSimpleName(); }
        java.util.BitSet bits = new java.util.BitSet();
        bits.set(0);
        bits.set(3);
        bits.set(64);
        String s11 = g.toJson(bits);
        java.util.BitSet bitsBack = g.fromJson("[1,0,0,1]", java.util.BitSet.class);
        String s12 = bitsBack.toString();
        java.util.concurrent.atomic.AtomicInteger ai = new java.util.concurrent.atomic.AtomicInteger(5);
        String s13 = g.toJson(ai);
        java.util.concurrent.atomic.AtomicLong al = new java.util.concurrent.atomic.AtomicLong(7);
        String s14 = g.toJson(al);
        java.util.concurrent.atomic.AtomicBoolean ab = new java.util.concurrent.atomic.AtomicBoolean(true);
        String s15 = g.toJson(ab);
        java.util.concurrent.atomic.AtomicIntegerArray aia = new java.util.concurrent.atomic.AtomicIntegerArray(2);
        aia.set(0, 1);
        aia.set(1, 2);
        String s16 = g.toJson(aia);
        java.util.concurrent.atomic.AtomicLongArray ala = new java.util.concurrent.atomic.AtomicLongArray(2);
        ala.set(0, 3);
        ala.set(1, 4);
        String s17 = g.toJson(ala);
        String s18 = g.toJson(new int[]{1, 2, 3});
        String s19 = g.toJson(Arrays.asList("a", "b"));
        Map<String, Integer> map = new LinkedHashMap<>();
        map.put("x", 1);
        map.put("y", 2);
        String s20 = g.toJson(map);
        String s21 = g.toJson(Color.RED);
        return s1 + "|" + s2 + "|" + s3 + "|" + bd + "|" + bi + "|" + s4 + "|" + u + "|" + s5 + "|" + s6 + "|" + s7 + "|" + s8
                + "|" + s9 + "|" + s10 + "|" + s11 + "|" + s12 + "|" + s13 + "|" + s14 + "|" + s15 + "|" + s16 + "|" + s17
                + "|" + s18 + "|" + s19 + "|" + s20 + "|" + s21;
    }

    public static String builderMore() {
        Gson g = new GsonBuilder().setLongSerializationPolicy(LongSerializationPolicy.STRING).create();
        String s1 = g.toJson(123L);
        Gson g2 = new GsonBuilder().setObjectToNumberStrategy(ToNumberPolicy.LAZILY_PARSED_NUMBER).create();
        Object o2 = g2.fromJson("{\"a\":1,\"b\":1.5}", Object.class);
        String s2 = o2.toString();
        Gson g3 = new GsonBuilder().setObjectToNumberStrategy(ToNumberPolicy.BIG_DECIMAL).create();
        Object o3 = g3.fromJson("{\"a\":1.5}", Object.class);
        String s3 = o3.toString();
        Gson g4 = new GsonBuilder().setNumberToNumberStrategy(ToNumberPolicy.DOUBLE).create();
        Number n4 = g4.fromJson("1", Number.class);
        String s4 = n4.getClass().getSimpleName() + ":" + n4;
        Gson g5 = new GsonBuilder().setNumberToNumberStrategy(ToNumberPolicy.LONG_OR_DOUBLE).create();
        Number n5 = g5.fromJson("1", Number.class);
        Number n6 = g5.fromJson("1.5", Number.class);
        String s5 = n5.getClass().getSimpleName() + ":" + n5 + "|" + n6.getClass().getSimpleName() + ":" + n6;
        Item item = new Item("n", 1);
        item.exposed = "e";
        String s6 = new GsonBuilder().setFieldNamingPolicy(FieldNamingPolicy.UPPER_CAMEL_CASE).create().toJson(item);
        String s7 = new GsonBuilder().setFieldNamingPolicy(FieldNamingPolicy.LOWER_CASE_WITH_DASHES).create().toJson(item);
        String s8 = new GsonBuilder().setFieldNamingPolicy(FieldNamingPolicy.LOWER_CASE_WITH_DOTS).create().toJson(item);
        String s9 = new GsonBuilder().setFieldNamingPolicy(FieldNamingPolicy.UPPER_CASE_WITH_UNDERSCORES).create().toJson(item);
        String s10 = new GsonBuilder().setFieldNamingPolicy(FieldNamingPolicy.UPPER_CAMEL_CASE_WITH_SPACES).create().toJson(item);
        String s11 = new GsonBuilder().setFieldNamingPolicy(FieldNamingPolicy.IDENTITY).create().toJson(item);
        String s12 = new GsonBuilder().setDateFormat("yyyy/MM/dd HH:mm:ss").create().toJson(new Date(0));
        String s13 = new GsonBuilder().setDateFormat(java.text.DateFormat.SHORT).create().toJson(new Date(0));
        String s14 = new GsonBuilder().setVersion(1.5).create().toJson(item);
        String s15 = new GsonBuilder().setExclusionStrategies(new SkipCount()).create().toJson(item);
        Gson g16 = new GsonBuilder().addDeserializationExclusionStrategy(new SkipCount()).create();
        Item back16 = g16.fromJson("{\"item_name\":\"x\",\"count\":5,\"exposed\":\"e\"}", Item.class);
        String s16 = back16.name + ":" + back16.count + ":" + back16.exposed;
        Gson g17 = new GsonBuilder().serializeNulls().create();
        String s17 = g17.toJson(item);
        boolean s18 = g17.serializeNulls();
        boolean s19 = g17.htmlSafe();
        String s20 = g17.fieldNamingStrategy() == null ? "null" : "set";
        Gson g21 = g17.newBuilder().disableHtmlEscaping().create();
        String s21 = g21.toJson("<a>");
        String s22 = g21.toString().isEmpty() ? "empty" : "nonempty";
        return s1 + "|" + s2 + "|" + s3 + "|" + s4 + "|" + s5 + "|" + s6 + "|" + s7 + "|" + s8 + "|" + s9 + "|" + s10 + "|" + s11
                + "|" + s12 + "|" + s13 + "|" + s14 + "|" + s15 + "|" + s16 + "|" + s17 + "|" + s18 + "|" + s19 + "|" + s20 + "|" + s21 + "|" + s22;
    }


    public class InnerBox { public int x = 1; }

    public static class NoCtor { public int x; public NoCtor(int x) { this.x = x; } }

    public static class Plain { public String foo; public Plain() {} }

    public static class AltNaming implements FieldNamingStrategy {
        public String translateName(java.lang.reflect.Field f) { return "n_" + f.getName(); }
        public List<String> alternateNames(java.lang.reflect.Field f) { return Arrays.asList("alt_" + f.getName()); }
    }

    public static class SkipClass implements ExclusionStrategy {
        public boolean shouldSkipField(FieldAttributes f) { return false; }
        public boolean shouldSkipClass(Class<?> c) { return c == Custom.class; }
    }

    public static class FieldAdapter extends TypeAdapter<String> {
        public void write(JsonWriter out, String value) throws IOException { out.value("F:" + value); }
        public String read(JsonReader in) throws IOException { return "R:" + in.nextString(); }
    }

    public static class FieldAnnotated {
        @JsonAdapter(FieldAdapter.class)
        public String v;
        public FieldAnnotated() {}
    }

    public static class ClassFactory implements TypeAdapterFactory {
        @SuppressWarnings("unchecked")
        public <T> TypeAdapter<T> create(Gson gson, TypeToken<T> type) {
            if (type.getRawType() != FactoryBox.class) return null;
            return (TypeAdapter<T>) new TypeAdapter<FactoryBox>() {
                public void write(JsonWriter out, FactoryBox value) throws IOException { out.value("F:" + value.v); }
                public FactoryBox read(JsonReader in) throws IOException { return new FactoryBox(in.nextString().substring(2)); }
            };
        }
    }

    @JsonAdapter(value = ClassFactory.class, nullSafe = false)
    public static class FactoryBox {
        public String v;
        public FactoryBox() {}
        public FactoryBox(String v) { this.v = v; }
    }

    public static class NullAdapter extends TypeAdapter<NullBox> {
        public void write(JsonWriter out, NullBox value) throws IOException {
            if (value == null) out.value("NULL"); else out.value("V:" + value.v);
        }
        public NullBox read(JsonReader in) throws IOException {
            if (in.peek() == JsonToken.NULL) { in.nextNull(); return null; }
            return new NullBox(in.nextString());
        }
    }

    @JsonAdapter(value = NullAdapter.class, nullSafe = false)
    public static class NullBox {
        public String v;
        public NullBox() {}
        public NullBox(String v) { this.v = v; }
    }

    public static class Outer<T> { public class Inner<U> { public U u; } }

    public static class GenericProbe<T extends Number> { public T value; }

    public static String edgeCases() throws Exception {
        JsonReader nr = new JsonReader(new StringReader("[[[1]]]"));
        nr.setNestingLimit(2);
        String nestErr = "ok";
        try { nr.beginArray(); nr.beginArray(); nr.beginArray(); } catch (Throwable t) { nestErr = t.getClass().getSimpleName(); }
        StringWriter sw = new StringWriter();
        JsonWriter w = new JsonWriter(sw);
        String closeErr = "ok";
        w.beginArray(); w.endArray(); w.close();
        try { w.value(1); } catch (Throwable t) { closeErr = t.getClass().getSimpleName(); }
        StringWriter sw2 = new StringWriter();
        JsonWriter w2 = new JsonWriter(sw2);
        w2.jsonValue("not json");
        w2.close();
        String rawJsonValue = sw2.toString();
        StringWriter sw3 = new StringWriter();
        JsonWriter w3 = new JsonWriter(sw3);
        boolean styleCompact = w3.getFormattingStyle().equals(FormattingStyle.COMPACT);
        String styleIndent = w3.getFormattingStyle().getIndent();
        StringWriter sw4 = new StringWriter();
        JsonWriter w4 = new JsonWriter(sw4);
        w4.setLenient(true);
        w4.beginArray(); w4.value(Double.NaN); w4.value(Double.POSITIVE_INFINITY); w4.endArray(); w4.close();
        String lenientFloats = sw4.toString();
        StringWriter sw5 = new StringWriter();
        JsonWriter w5 = new JsonWriter(sw5);
        String nanErr = "ok";
        try { w5.beginArray(); w5.value(Double.NaN); } catch (Throwable t) { nanErr = t.getClass().getSimpleName(); }
        FieldAttributes fa = new FieldAttributes(Item.class.getDeclaredField("name"));
        String faStr = fa.toString();
        String faName = fa.getName();
        String faDecl = fa.getDeclaringClass().getSimpleName();
        String faType = fa.getDeclaredType().getTypeName();
        String faDeclClass = fa.getDeclaredClass().getSimpleName();
        boolean faPub = fa.hasModifier(java.lang.reflect.Modifier.PUBLIC);
        boolean faStatic = fa.hasModifier(java.lang.reflect.Modifier.STATIC);
        SerializedName sn = fa.getAnnotation(SerializedName.class);
        int faAnns = fa.getAnnotations().size();
        Gson gAlt = new GsonBuilder().setFieldNamingStrategy(new AltNaming()).create();
        Plain plain = new Plain();
        plain.foo = "v";
        String altJson = gAlt.toJson(plain);
        Plain altBack = gAlt.fromJson("{\"alt_foo\":\"x\"}", Plain.class);
        Gson gSkip = new GsonBuilder().addSerializationExclusionStrategy(new SkipClass()).create();
        String skipClassJson = gSkip.toJson(new Custom("x"));
        Custom skipClassBack = gSkip.fromJson("{\"value\":\"y\"}", Custom.class);
        Gson g = new Gson();
        String defaultDate = g.toJson(new Date(0));
        Date defaultDateBack = g.fromJson(defaultDate, Date.class);
        Gson gPair = new GsonBuilder().setDateFormat(java.text.DateFormat.SHORT, java.text.DateFormat.MEDIUM).create();
        String pairDate = gPair.toJson(new Date(0));
        Date pairDateBack = gPair.fromJson(pairDate, Date.class);
        Calendar cal = Calendar.getInstance(TimeZone.getTimeZone("UTC"));
        cal.setTimeInMillis(1234567890123L);
        String calJson = g.toJson(cal);
        Calendar calBack = g.fromJson(calJson, Calendar.class);
        Gson gInner = new GsonBuilder().disableInnerClassSerialization().create();
        String innerSer = gInner.toJson(new GsonGuest().new InnerBox());
        String innerDeser = String.valueOf(gInner.fromJson("{\"x\":2}", InnerBox.class));
        Gson gUnsafe = new GsonBuilder().disableJdkUnsafe().create();
        String unsafeErr = "ok";
        try { gUnsafe.fromJson("{\"x\":1}", NoCtor.class); } catch (Throwable t) { unsafeErr = t.getClass().getSimpleName(); }
        Gson gFilter = new GsonBuilder().addReflectionAccessFilter(new ReflectionAccessFilter() {
            public FilterResult check(Class<?> rawType) { return FilterResult.ALLOW; }
        }).create();
        String filterJson = gFilter.toJson(plain);
        String nullBoxJson = g.toJson(null, NullBox.class);
        NullBox nullBoxBack = g.fromJson("\"NULL\"", NullBox.class);
        String factoryBoxJson = g.toJson(new FactoryBox("f"));
        FactoryBox factoryBoxBack = g.fromJson("\"F:f2\"", FactoryBox.class);
        FieldAnnotated fieldAnnotated = new FieldAnnotated();
        fieldAnnotated.v = "a";
        String fieldAnnJson = g.toJson(fieldAnnotated);
        FieldAnnotated fieldAnnBack = g.fromJson("{\"v\":\"b\"}", FieldAnnotated.class);
        JsonPrimitive sp = new JsonPrimitive("123");
        String spNum = sp.getAsNumber().getClass().getSimpleName();
        String spBi = sp.getAsBigInteger().getClass().getSimpleName();
        int spByte = sp.getAsByte();
        int spShort = sp.getAsShort();
        JsonPrimitive np = new JsonPrimitive(123);
        String npNum = np.getAsNumber().getClass().getSimpleName();
        JsonPrimitive dp = new JsonPrimitive(new java.math.BigDecimal("2.50"));
        String dpNum = dp.getAsNumber().getClass().getSimpleName();
        JsonPrimitive parsedNum = JsonParser.parseString("123").getAsJsonPrimitive();
        String parsedNumClass = parsedNum.getAsNumber().getClass().getSimpleName();
        JsonPrimitive strTrue = new JsonPrimitive("true");
        boolean strTrueIsBool = strTrue.isBoolean();
        boolean strTrueBool = strTrue.getAsBoolean();
        JsonArray ja = new JsonArray();
        ja.add(1); ja.add("x"); ja.add(true);
        JsonElement old = ja.set(1, new JsonPrimitive("y"));
        boolean containsY = ja.contains(new JsonPrimitive("y"));
        ja.remove(0);
        boolean contains1 = ja.contains(new JsonPrimitive(1));
        JsonArray other = new JsonArray();
        other.add(9);
        ja.addAll(other);
        StringBuilder iter = new StringBuilder();
        for (JsonElement e : ja) iter.append(e.toString());
        JsonObject jo = new JsonObject();
        jo.addProperty("a", 1); jo.addProperty("b", "s"); jo.addProperty("c", true);
        jo.addProperty("d", 'x'); jo.addProperty("e", 1.5);
        String joStr = jo.toString();
        int joSize = jo.size();
        boolean joEmpty = jo.isEmpty();
        boolean joHas = jo.has("a");
        String joPrim = jo.getAsJsonPrimitive("a").toString();
        JsonElement joRemoved = jo.remove("b");
        String joAfter = jo.toString();
        JsonReader pr = new JsonReader(new StringReader("[1,2]"));
        pr.beginArray();
        boolean h1 = pr.hasNext();
        JsonToken pk = pr.peek();
        int v1 = pr.nextInt();
        boolean h2 = pr.hasNext();
        int v2 = pr.nextInt();
        boolean h3 = pr.hasNext();
        pr.endArray();
        JsonReader lr = new JsonReader(new StringReader("//c\n{a:'x', b:[1,2], c:NaN, d:Infinity}"));
        lr.setLenient(true);
        lr.beginObject();
        String ln1 = lr.nextName(); String lv1 = lr.nextString();
        String ln2 = lr.nextName(); lr.beginArray(); int la1 = lr.nextInt(); int la2 = lr.nextInt(); lr.endArray();
        String ln3 = lr.nextName(); double lnan = lr.nextDouble();
        String ln4 = lr.nextName(); double linf = lr.nextDouble();
        lr.endObject();
        JsonReader jr = new JsonReader(new StringReader("{\"a\":1}"));
        JsonElement pe = JsonParser.parseReader(jr);
        JsonStreamParser sp2 = new JsonStreamParser(new StringReader("1 2"));
        int cnt = 0;
        while (sp2.hasNext()) { sp2.next(); cnt++; }
        TypeToken<?> owner = new TypeToken<Outer<String>.Inner<Integer>>() {};
        String ownerTypeName = owner.getType().getTypeName();
        String ownerName = ((java.lang.reflect.ParameterizedType) owner.getType()).getOwnerType().getTypeName();
        java.lang.reflect.TypeVariable<?> tv = GenericProbe.class.getTypeParameters()[0];
        String tvName = tv.getName();
        String tvBound = tv.getBounds()[0].getTypeName();
        String ttStr = new TypeToken<List<String>>() {}.toString();
        int ttHash = new TypeToken<List<String>>() {}.hashCode();
        boolean ttEqHash = new TypeToken<List<String>>() {}.hashCode() == ttHash;
        Gson gSerOnly = new GsonBuilder().registerTypeAdapter(Custom.class, new CustomSerializer()).create();
        String serOnly = gSerOnly.toJson(new Custom("s"));
        Custom serOnlyBack = gSerOnly.fromJson("{\"value\":\"b\"}", Custom.class);
        Gson gDeserOnly = new GsonBuilder().registerTypeAdapter(Custom.class, new CustomDeserializer()).create();
        String deserOnly = gDeserOnly.toJson(new Custom("s"));
        Custom deserOnlyBack = gDeserOnly.fromJson("{\"ser\":\"b\"}", Custom.class);
        Gson gCreator = new GsonBuilder().registerTypeAdapter(NoCtor.class, new InstanceCreator<NoCtor>() {
            public NoCtor createInstance(Type type) { return new NoCtor(7); }
        }).create();
        NoCtor nc = gCreator.fromJson("{\"x\":9}", NoCtor.class);
        String jeNull = g.toJson(JsonParser.parseString("{\"a\":null,\"b\":1}"));
        Gson gNulls = new GsonBuilder().serializeNulls().create();
        String treeNulls = gNulls.toJsonTree(new Item("x", 1)).toString();
        String empty = String.valueOf(g.fromJson("", Object.class));
        String ws = String.valueOf(g.fromJson("  ", Object.class));
        String trailingErr = "ok";
        try { g.fromJson("{} x", Object.class); } catch (Throwable t) { trailingErr = t.getClass().getSimpleName(); }
        JsonReader jrTrailing = new JsonReader(new StringReader("{} {}"));
        Object readerTrailing = g.fromJson(jrTrailing, Object.class);
        JsonObject liveParent = new JsonObject();
        JsonObject liveChild = new JsonObject();
        liveParent.add("c", liveChild);
        liveChild.addProperty("x", 1);
        String liveParentStr = liveParent.toString();
        boolean liveIdentity = liveParent.get("c") == liveChild;
        JsonArray liveArr = new JsonArray();
        JsonObject liveChild2 = new JsonObject();
        liveArr.add(liveChild2);
        liveChild2.addProperty("y", 2);
        String liveArrStr = liveArr.toString();
        boolean liveArrIdentity = liveArr.get(0) == liveChild2;
        JsonObject addNull = new JsonObject();
        addNull.addProperty("a", 1);
        addNull.add("a", null);
        String addNullStr = addNull.toString() + ":" + addNull.has("a");
        JsonArray arrNull = new JsonArray();
        arrNull.add(1);
        arrNull.add((JsonElement) null);
        String arrNullStr = arrNull.toString();
        JsonArray remArr = new JsonArray();
        remArr.add("a"); remArr.add("b");
        boolean removedB = remArr.remove(new JsonPrimitive("b"));
        String remArrStr = remArr.toString();
        return nestErr + "|" + closeErr + "|" + rawJsonValue + "|" + styleCompact + ":" + styleIndent + "|" + lenientFloats
                + "|" + nanErr + "|" + faStr + "|" + faName + "|" + faDecl + "|" + faType + "|" + faDeclClass + "|" + faPub
                + ":" + faStatic + "|" + sn.value() + "|" + faAnns + "|" + altJson + "|" + altBack.foo + "|" + skipClassJson
                + "|" + (skipClassBack == null) + "|" + defaultDate + "|" + defaultDateBack.getTime() + "|" + pairDate
                + "|" + pairDateBack.getTime() + "|" + calJson + "|" + calBack.getTimeInMillis() + "|" + innerSer + "|"
                + innerDeser + "|" + unsafeErr + "|" + filterJson + "|" + nullBoxJson + "|" + nullBoxBack.v + "|"
                + factoryBoxJson + "|" + factoryBoxBack.v + "|" + fieldAnnJson + "|" + fieldAnnBack.v + "|" + spNum + "|"
                + spBi + "|" + spByte + "|" + spShort + "|" + npNum + "|" + dpNum + "|" + parsedNumClass + "|"
                + strTrueIsBool + ":" + strTrueBool + "|" + old + "|" + containsY + "|" + contains1 + "|" + ja.toString()
                + "|" + iter + "|" + joStr + "|" + joSize + "|" + joEmpty + "|" + joHas + "|" + joPrim + "|" + joRemoved
                + "|" + joAfter + "|" + h1 + ":" + pk.name() + ":" + v1 + ":" + h2 + ":" + v2 + ":" + h3 + "|" + ln1 + lv1
                + ln2 + la1 + la2 + ln3 + Double.isNaN(lnan) + ln4 + (linf == Double.POSITIVE_INFINITY) + "|" + pe + "|"
                + cnt + "|" + ownerTypeName + "|" + ownerName + "|" + tvName + "|" + tvBound + "|" + ttStr + "|" + ttEqHash
                + "|" + serOnly + "|" + serOnlyBack.value + "|" + deserOnly + "|" + deserOnlyBack.value + "|" + nc.x + "|"
                + jeNull + "|" + treeNulls + "|" + empty + "|" + ws + "|" + trailingErr + "|" + readerTrailing + "|"
                + liveParentStr + "|" + liveIdentity + "|" + liveArrStr + "|" + liveArrIdentity + "|" + addNullStr + "|"
                + arrNullStr + "|" + removedB + ":" + remArrStr;
    }

    public static String main() throws Exception {
        return treeAndStream() + "##" + builderAndReflection() + "##" + customAdapters() + "##"
                + genericsAndAnnotations() + "##" + builderOptions() + "##" + mapAndComplexKeys() + "##"
                + treeApis() + "##" + streamDetails() + "##" + reflectionAndGenerics() + "##"
                + builtinTypes() + "##" + builderMore() + "##" + edgeCases();
    }
}
