import java.io.*;
import java.lang.reflect.*;
import java.util.*;
import java.security.*;
import java.util.zip.*;
import java.time.*;
import java.text.*;
import java.math.RoundingMode;
import java.lang.invoke.*;
import java.util.function.*;
import java.util.regex.*;
import java.util.stream.*;

public class P0Guest {
    record Point(int x, int y) {}
    interface Greeter { String greet(String name); int add(int a, int b); }
    static int SF = 7;
    int inst = 9;

    static class Box {
        int value;
        Box(int value) { this.value = value; }
        @Override public boolean equals(Object o) { return o instanceof Box b && b.value == value; }
        @Override public int hashCode() { return value * 31; }
        @Override public String toString() { return "Box(" + value + ")"; }
    }

    static class Counter extends ClassValue<Integer> {
        int calls;
        @Override protected Integer computeValue(Class<?> type) { calls++; return calls; }
    }

    static String pattern(Object o) {
        return switch (o) {
            case Point p -> "point:" + p.x() + "," + p.y();
            case String s when s.length() > 2 -> "long:" + s;
            case String s -> "short:" + s;
            case null -> "null";
            default -> "other";
        };
    }

    public static String main() throws Throwable {
        StringBuilder out = new StringBuilder();
        out.append("strhash=").append("hello".hashCode()).append("|");
        out.append("strhash2=").append("".hashCode()).append("|");
        out.append("valueOf=").append(String.valueOf(true)).append(",").append(String.valueOf(false)).append("|");
        out.append("format=").append(String.format("%s=%d %.2f %x", "a", 1, 2.5, 255)).append("|");
        out.append("cmp=").append("abc".compareTo("abd")).append(",").append("abc".compareTo("ab")).append("|");
        out.append("objhash=").append(Objects.hash("a", 1)).append("|");
        out.append("objhash2=").append(Objects.hashCode("hello")).append("|");
        out.append("objeq=").append(Objects.equals(new Box(1), new Box(1))).append(",").append(Objects.equals(new Box(1), new Box(2))).append("|");

        List<Integer> list = new ArrayList<>(List.of(10, 2, 1));
        list.sort(null);
        out.append("listsort=").append(list).append("|");
        int[] arr = {10, 2, 1};
        Arrays.sort(arr);
        out.append("arrsort=").append(Arrays.toString(arr)).append("|");
        out.append("streamsort=").append(Stream.of(10, 2, 1).sorted().toList()).append("|");
        List<String> words = new ArrayList<>(List.of("bb", "a", "ccc"));
        words.sort(Comparator.comparing(String::length).reversed());
        out.append("cmpsort=").append(words).append("|");
        List<Integer> desc = new ArrayList<>(List.of(1, 3, 2));
        desc.sort(Comparator.reverseOrder());
        out.append("rev=").append(desc).append("|");

        Set<Box> set = new HashSet<>();
        set.add(new Box(1));
        set.add(new Box(1));
        set.add(new Box(2));
        out.append("set=").append(set.size()).append(",").append(set.contains(new Box(2))).append(",").append(set.remove(new Box(1))).append(",").append(set.size()).append("|");
        Map<Box, String> map = new HashMap<>();
        map.put(new Box(1), "one");
        map.put(new Box(2), "two");
        out.append("map=").append(map.get(new Box(1))).append(",").append(map.containsKey(new Box(2))).append(",").append(map.remove(new Box(1), "bad")).append(",").append(map.remove(new Box(1), "one")).append(",").append(map.size()).append("|");
        Map<String, Integer> m2 = new HashMap<>();
        out.append("compute=").append(m2.computeIfAbsent("a", k -> 5)).append(",").append(m2.merge("a", 3, Integer::sum)).append(",").append(m2.replace("a", 9)).append(",").append(m2.get("a")).append("|");
        out.append("mapeq=").append(new HashMap<>(Map.of("a", 1)).equals(Map.of("a", 1))).append(",").append(Map.of("a", 1).hashCode()).append("|");

        List<String> l = new ArrayList<>(List.of("a", "b", "c"));
        l.add(1, "x");
        out.append("listops=").append(l).append(",").append(l.remove("x")).append(",").append(l.remove(0)).append(",").append(l.indexOf("c")).append(",").append(l.toArray().length).append(",").append(l.equals(List.of("b", "c"))).append(",").append(l.hashCode()).append("|");
        Set<String> s = new HashSet<>(List.of("a", "b"));
        s.addAll(List.of("b", "c"));
        out.append("setops=").append(s.size()).append(",").append(s.toArray().length).append(",").append(s.equals(Set.of("a", "b", "c"))).append(",").append(s.hashCode()).append("|");

        boolean immutable = false;
        try { List.of("a").add("b"); } catch (UnsupportedOperationException e) { immutable = true; }
        boolean dupSet = false;
        try { Set.of("a", "a"); } catch (IllegalArgumentException e) { dupSet = true; }
        boolean dupMap = false;
        try { Map.of("a", 1, "a", 2); } catch (IllegalArgumentException e) { dupMap = true; }
        boolean unmod = false;
        try { Collections.unmodifiableList(new ArrayList<>(List.of("a"))).add("b"); } catch (UnsupportedOperationException e) { unmod = true; }
        out.append("immut=").append(immutable).append(",").append(dupSet).append(",").append(dupMap).append(",").append(unmod).append("|");

        out.append("box=").append(Integer.valueOf(5).equals(Integer.valueOf(5))).append(",").append(Integer.valueOf(5).hashCode()).append(",").append(Integer.compare(1, 2)).append(",").append(Integer.valueOf("42")).append(",").append(Integer.parseInt("ff", 16)).append(",").append(Long.valueOf("123")).append(",").append(Boolean.valueOf("TRUE")).append(",").append(Boolean.hashCode(true)).append(",").append(Character.valueOf('a').equals(Character.valueOf('a'))).append(",").append(Double.valueOf(1.5).compareTo(Double.valueOf(2.5))).append("|");

        Exception ex = new IllegalArgumentException("bad");
        out.append("ex=").append(ex.getMessage()).append(",").append(ex.toString()).append(",").append(ex.getCause() == null).append("|");

        Random r = new Random(1);
        out.append("rand=").append(r.nextLong()).append(",").append(r.nextInt()).append(",").append(r.nextInt(100)).append(",").append(r.nextBoolean()).append(",").append(r.nextDouble()).append("|");
        Random r1 = new Random();
        Random r2 = new Random();
        out.append("randdiff=").append(r1.nextInt() != r2.nextInt()).append("|");

        out.append("time=").append(System.currentTimeMillis() > 0).append(",").append(new Date().getTime() > 0).append(",").append(Calendar.getInstance().get(Calendar.YEAR) > 2000).append(",").append(System.nanoTime() >= 0).append("|");

        Point p = new Point(1, 2);
        out.append("record=").append(p.toString()).append(",").append(p.equals(new Point(1, 2))).append(",").append(p.equals(new Point(1, 3))).append(",").append(p.hashCode()).append("|");
        out.append("switch=").append(pattern(p)).append(",").append(pattern("abcd")).append(",").append(pattern("ab")).append(",").append(pattern(null)).append(",").append(pattern(42)).append("|");

        Counter counter = new Counter();
        out.append("classvalue=").append(counter.get(String.class)).append(",").append(counter.get(String.class)).append(",").append(counter.get(Integer.class)).append(",").append(counter.calls).append("|");

        int[] src = {1, 2, 3, 4};
        int[] dst = new int[4];
        System.arraycopy(src, 1, dst, 0, 3);
        out.append("arraycopy=").append(Arrays.toString(dst)).append("|");

        out.append("math=").append(Math.hypot(3, 4)).append(",").append(Math.signum(-2.5)).append(",").append(Math.random() >= 0 && Math.random() < 1).append("|");
        out.append("thread=").append(Thread.currentThread().getName()).append(",").append(Thread.currentThread().isInterrupted()).append("|");

        Object lock = new Object();
        int sync = 0;
        synchronized (lock) { sync = 7; }
        out.append("sync=").append(sync).append("|");

        Class<?> cls = Class.forName("P0Guest$Box");
        Method[] methods = cls.getDeclaredMethods();
        Method toString = cls.getDeclaredMethod("toString");
        Constructor<?> ctor = cls.getDeclaredConstructor(int.class);
        Object box = ctor.newInstance(9);
        Field field = cls.getDeclaredField("value");
        field.setAccessible(true);
        field.setInt(box, 11);
        out.append("reflect=").append(cls.getSimpleName()).append(",").append(methods.length > 0).append(",").append(toString.invoke(box)).append(",").append(field.getInt(box)).append("|");

        Matcher gm = Pattern.compile("(\\w+)=(\\d+)").matcher("a=12");
        gm.find();
        out.append("regex=").append(Pattern.compile("a+b").matcher("aaab").matches()).append(",")
                .append(Pattern.compile("\\d+").matcher("x123y").find()).append(",")
                .append(gm.group(1)).append(",")
                .append(gm.group(2)).append(",")
                .append("abc123".replaceAll("\\d+", "#")).append(",")
                .append("abc123".replaceFirst("\\d+", "#")).append(",")
                .append("a,b,,c,".split(",").length).append(",")
                .append("hello".matches("h.*o")).append(",")
                .append(Pattern.compile("[a-c]+").matcher("xxabcxx").find()).append(",")
                .append(Pattern.compile("(?i)abc").matcher("ABC").matches()).append("|");

        new File("config").mkdirs();
        ByteArrayOutputStream baos = new ByteArrayOutputStream();
        baos.write("hi".getBytes());
        baos.write(33);
        byte[] bytes = baos.toByteArray();
        ByteArrayInputStream bais = new ByteArrayInputStream(bytes);
        String byteRead = new String(bais.readAllBytes());
        FileOutputStream fos = new FileOutputStream("config/p0test.txt");
        fos.write("hello".getBytes());
        fos.close();
        FileInputStream fis = new FileInputStream("config/p0test.txt");
        String fileRead = new String(fis.readAllBytes());
        fis.close();
        FileWriter fw = new FileWriter("config/p0test.txt");
        fw.write("world");
        fw.close();
        FileReader fr = new FileReader("config/p0test.txt");
        char[] cbuf = new char[5];
        int readCount = fr.read(cbuf);
        fr.close();
        PrintWriter pw = new PrintWriter("config/p0print.txt");
        pw.println("line1");
        pw.printf("%s=%d%n", "x", 7);
        pw.close();
        BufferedReader br = new BufferedReader(new FileReader("config/p0print.txt"));
        String l1 = br.readLine();
        String l2 = br.readLine();
        br.close();
        out.append("io=").append(byteRead).append(",").append(fileRead).append(",")
                .append(new String(cbuf, 0, readCount)).append(",").append(l1).append(",").append(l2).append("|");

        out.append("dur=").append(Duration.ofMillis(1500)).append(",")
                .append(Duration.ofSeconds(1, 500_000_000).toMillis()).append(",")
                .append(Duration.ofSeconds(-1, 500_000_000)).append(",")
                .append(Duration.parse("PT1H2M3.5S").toMillis()).append(",")
                .append(Duration.ofMinutes(2).plusSeconds(3).getSeconds()).append(",")
                .append(Duration.ofMillis(1500).compareTo(Duration.ofSeconds(2))).append(",")
                .append(Duration.ZERO).append("|");
        out.append("inst=").append(Instant.ofEpochSecond(0, 1_000_000)).append(",")
                .append(Instant.ofEpochMilli(0)).append(",")
                .append(Instant.parse("2020-01-02T03:04:05.678Z").toEpochMilli()).append(",")
                .append(Instant.ofEpochSecond(1).plus(Duration.ofMillis(500))).append(",")
                .append(Instant.EPOCH).append("|");
        Properties props = new Properties();
        props.setProperty("a", "1");
        props.setProperty("b", "2");
        props.load(new StringReader("c=3\nd:4\n#x\n"));
        out.append("props=").append(props.getProperty("a")).append(",")
                .append(props.getProperty("x", "d")).append(",")
                .append(props.stringPropertyNames().size()).append(",")
                .append(props.getProperty("c")).append(",")
                .append(props.getProperty("d")).append(",")
                .append(props.propertyNames().hasMoreElements()).append("|");
        out.append("b64=").append(Base64.getEncoder().encodeToString("hello".getBytes())).append(",")
                .append(Base64.getUrlEncoder().withoutPadding().encodeToString(new byte[]{-1, -2, -3})).append(",")
                .append(new String(Base64.getDecoder().decode("aGVsbG8="))).append(",")
                .append(Base64.getMimeEncoder().encodeToString("hello world".getBytes())).append("|");
        MessageDigest sha = MessageDigest.getInstance("SHA-256");
        MessageDigest md5 = MessageDigest.getInstance("MD5");
        MessageDigest sha1 = MessageDigest.getInstance("SHA-1");
        MessageDigest sha512 = MessageDigest.getInstance("SHA-512");
        out.append("digest=").append(hex(sha.digest("abc".getBytes()))).append(",")
                .append(hex(md5.digest("abc".getBytes()))).append(",")
                .append(hex(sha1.digest("abc".getBytes()))).append(",")
                .append(hex(sha512.digest("abc".getBytes()))).append(",")
                .append(sha.getDigestLength()).append("|");
        CRC32 crc = new CRC32();
        crc.update("hello".getBytes());
        Adler32 adler = new Adler32();
        adler.update("hello".getBytes());
        out.append("crc=").append(crc.getValue()).append(",").append(adler.getValue()).append("|");
        SecureRandom sr = new SecureRandom();
        byte[] rb = new byte[8];
        sr.nextBytes(rb);
        out.append("sr=").append(rb.length).append(",").append(sr.nextInt(10) >= 0 && sr.nextInt(10) < 10).append("|");
        Scanner sc = new Scanner("12 abc 3.5 true\nline2");
        out.append("scan=").append(sc.nextInt()).append(",").append(sc.next()).append(",")
                .append(sc.nextDouble()).append(",").append(sc.nextBoolean()).append(",")
                .append(sc.nextLine()).append(",").append(sc.hasNextLine()).append(",")
                .append(sc.nextLine()).append("|");
        Scanner sc2 = new Scanner("a,b,,c").useDelimiter(",");
        out.append("scan2=").append(sc2.next()).append(",").append(sc2.next()).append(",")
                .append(sc2.next()).append(",").append(sc2.next()).append(",").append(sc2.hasNext()).append("|");
        StringTokenizer st = new StringTokenizer("a,b,,c", ",");
        out.append("tok=").append(st.countTokens()).append(",").append(st.nextToken()).append(",")
                .append(st.nextToken()).append(",").append(st.nextToken()).append(",").append(st.hasMoreTokens()).append("|");
        StringTokenizer st2 = new StringTokenizer("a,b", ",", true);
        out.append("tok2=").append(st2.nextToken()).append(",").append(st2.nextToken()).append(",")
                .append(st2.nextToken()).append("|");
        GregorianCalendar gc = new GregorianCalendar(2020, Calendar.JANUARY, 2);
        out.append("greg=").append(gc.get(Calendar.YEAR)).append(",")
                .append(gc.isLeapYear(2020)).append(",")
                .append(gc.isLeapYear(2021)).append("|");
        SimpleDateFormat sdf = new SimpleDateFormat("yyyy-MM-dd HH:mm:ss");
        sdf.setTimeZone(TimeZone.getTimeZone("UTC"));
        out.append("sdf=").append(sdf.format(new Date(1577934245678L))).append(",")
                .append(sdf.parse("2020-01-02 03:04:05").getTime()).append(",")
                .append(new SimpleDateFormat("yyyy/MM/dd").format(new Date(0))).append("|");
        SimpleDateFormat sdf2 = new SimpleDateFormat("EEE, dd MMM yyyy HH:mm:ss Z", Locale.US);
        sdf2.setTimeZone(TimeZone.getTimeZone("UTC"));
        out.append("sdf2=").append(sdf2.format(new Date(0))).append("|");
        DecimalFormat df = new DecimalFormat("#,##0.00");
        out.append("df=").append(df.format(1234.5)).append(",")
                .append(new DecimalFormat("0.00%").format(0.1234)).append(",")
                .append(new DecimalFormat("0.##").format(1.2)).append(",")
                .append(new DecimalFormat("0.00").format(-3.5)).append(",")
                .append(df.parse("1,234.50")).append(",")
                .append(new DecimalFormat("0").format(2.5)).append(",")
                .append(new DecimalFormat("0").format(3.5)).append("|");
        DecimalFormat dfu = new DecimalFormat("0");
        dfu.setRoundingMode(RoundingMode.HALF_UP);
        out.append("dfu=").append(dfu.format(2.5)).append(",").append(dfu.getRoundingMode()).append("|");
        out.append("cur=").append(Currency.getInstance("USD").getSymbol(Locale.US)).append(",")
                .append(Currency.getInstance("USD").getDefaultFractionDigits()).append(",")
                .append(Currency.getInstance(Locale.US).getCurrencyCode()).append(",")
                .append(Currency.getInstance("JPY").getDefaultFractionDigits()).append(",")
                .append(NumberFormat.getCurrencyInstance(Locale.US).format(12.5)).append("|");
        MethodHandles.Lookup lookup = MethodHandles.lookup();
        MethodHandle valueOf = lookup.findStatic(String.class, "valueOf", MethodType.methodType(String.class, int.class));
        MethodHandle length = lookup.findVirtual(String.class, "length", MethodType.methodType(int.class));
        MethodHandle sbCtor = lookup.findConstructor(StringBuilder.class, MethodType.methodType(void.class, String.class));
        StringBuilder sb = (StringBuilder) sbCtor.invoke("abc");
        out.append("mh=").append((String) valueOf.invoke(42)).append(",")
                .append((int) length.invoke("hello")).append(",").append(sb.toString()).append(",")
                .append(valueOf.type().parameterCount()).append("|");
        P0Guest pg = new P0Guest();
        MethodHandle getter = lookup.findGetter(P0Guest.class, "inst", int.class);
        MethodHandle setter = lookup.findSetter(P0Guest.class, "inst", int.class);
        setter.invoke(pg, 12);
        MethodHandle sget = lookup.findStaticGetter(P0Guest.class, "SF", int.class);
        MethodHandle sset = lookup.findStaticSetter(P0Guest.class, "SF", int.class);
        sset.invoke(11);
        out.append("mhf=").append((int) getter.invoke(pg)).append(",").append((int) sget.invoke()).append(",").append(SF).append("|");
        VarHandle vh = lookup.findVarHandle(P0Guest.class, "inst", int.class);
        out.append("vh=").append(vh.get(pg)).append(",").append(vh.compareAndSet(pg, 12, 20)).append(",")
                .append(vh.get(pg)).append(",").append(vh.getAndAdd(pg, 5)).append(",").append(vh.get(pg)).append("|");
        VarHandle svh = lookup.findStaticVarHandle(P0Guest.class, "SF", int.class);
        svh.set(13);
        out.append("svh=").append(svh.get()).append(",").append(SF).append("|");
        int[] va = new int[3];
        VarHandle avh = MethodHandles.arrayElementVarHandle(int[].class);
        avh.set(va, 1, 42);
        out.append("avh=").append(avh.get(va, 1)).append(",").append(va[1]).append("|");
        InvocationHandler handler = (proxy, method, args) -> {
            if (method.getName().equals("greet")) return "hi " + args[0];
            if (method.getName().equals("add")) return (Integer) args[0] + (Integer) args[1];
            return null;
        };
        Greeter greeter = (Greeter) Proxy.newProxyInstance(P0Guest.class.getClassLoader(), new Class<?>[]{Greeter.class}, handler);
        out.append("proxy=").append(greeter.greet("bob")).append(",").append(greeter.add(2, 3)).append(",")
                .append(Proxy.isProxyClass(greeter.getClass())).append(",")
                .append(Proxy.getInvocationHandler(greeter) == handler).append("|");

        return out.toString();
    }

    static String hex(byte[] data) {
        StringBuilder sb = new StringBuilder();
        for (byte b : data) sb.append(String.format("%02x", b & 0xff));
        return sb.toString();
    }

    public static void main(String[] args) throws Throwable {
        System.out.println(main());
    }
}
