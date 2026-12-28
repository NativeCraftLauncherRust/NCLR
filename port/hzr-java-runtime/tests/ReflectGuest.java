import java.io.*;
import java.lang.annotation.*;
import java.lang.reflect.*;
import java.util.*;
import java.util.concurrent.*;

public class ReflectGuest {
    @Retention(RetentionPolicy.RUNTIME)
    @interface Marker { String value(); }

    interface Greeter {
        default String greet(String name) { return "hi " + name; }
        static String staticGreet() { return "static"; }
    }

    static class Base {
        @Marker("base")
        public int baseField = 1;
        private int hidden = 2;
        public String baseMethod() { return "base"; }
    }

    @Marker("child")
    static class Child extends Base implements Greeter {
        @Marker("childField")
        public int childField = 3;
        @Marker("ctor")
        public Child() {}
        @Marker("childMethod")
        public String childMethod() { return "child"; }
    }

    public static String reflection() throws Exception {
        Method[] methods = Child.class.getMethods();
        List<String> names = new ArrayList<>();
        for (Method m : methods) names.add(m.getName());
        Collections.sort(names);
        Field[] fields = Child.class.getFields();
        List<String> fieldNames = new ArrayList<>();
        for (Field f : fields) fieldNames.add(f.getName());
        Collections.sort(fieldNames);
        Field[] declared = Child.class.getDeclaredFields();
        List<String> declaredNames = new ArrayList<>();
        for (Field f : declared) declaredNames.add(f.getName());
        Collections.sort(declaredNames);
        Child child = new Child();
        Method greet = Child.class.getMethod("greet", String.class);
        Method base = Child.class.getMethod("baseMethod");
        String invoked = greet.invoke(child, "x") + ":" + base.invoke(child);
        Marker classMarker = Child.class.getAnnotation(Marker.class);
        Marker methodMarker = Child.class.getMethod("childMethod").getAnnotation(Marker.class);
        Marker ctorMarker = Child.class.getDeclaredConstructor().getAnnotation(Marker.class);
        Marker fieldMarker = Child.class.getField("childField").getAnnotation(Marker.class);
        boolean present = Child.class.isAnnotationPresent(Marker.class)
                && Child.class.getMethod("childMethod").isAnnotationPresent(Marker.class)
                && !Child.class.getMethod("baseMethod").isAnnotationPresent(Marker.class);
        int counts = Child.class.getAnnotations().length
                + Child.class.getMethod("childMethod").getAnnotations().length
                + Child.class.getDeclaredConstructor().getAnnotations().length
                + Child.class.getField("childField").getAnnotations().length;
        return names + "|" + fieldNames + "|" + declaredNames + "|" + invoked + "|"
                + classMarker.value() + ":" + methodMarker.value() + ":" + ctorMarker.value() + ":" + fieldMarker.value()
                + ":" + present + ":" + counts;
    }

    public static String ioAndConcurrency() throws Exception {
        StringReader sr = new StringReader("aé中b");
        char[] buf = new char[4];
        int n = sr.read(buf, 0, 4);
        String read = new String(buf, 0, n);
        int next = sr.read();
        sr.close();
        StringReader sr2 = new StringReader("aé中b");
        long skipped = sr2.skip(2);
        int afterSkip = sr2.read();
        sr2.close();
        StringWriter sw = new StringWriter();
        PrintWriter pw = new PrintWriter(sw);
        pw.append('x').append("yz").append("12345", 1, 3);
        pw.flush();
        String appended = sw.toString();
        ExecutorService ex = Executors.newSingleThreadExecutor();
        CompletableFuture<String> f = CompletableFuture.supplyAsync(() -> "sup");
        CompletableFuture<Integer> f2 = f.thenApply(s -> s.length());
        CompletableFuture<Integer> f3 = CompletableFuture.completedFuture(4)
                .thenCombine(CompletableFuture.completedFuture(5), (a, b) -> a + b);
        CompletableFuture<Integer> f4 = CompletableFuture.completedFuture(2)
                .thenCompose(v -> CompletableFuture.completedFuture(v * 3));
        CompletableFuture<String> f5 = CompletableFuture.<String>failedFuture(new RuntimeException("bad"))
                .exceptionally(e -> "caught");
        CompletableFuture<String> f6 = CompletableFuture.completedFuture("ok")
                .handle((v, e) -> v + ":" + (e == null));
        Future<?> submitted = ex.submit(() -> {});
        submitted.get();
        Future<String> submitted2 = ex.submit(() -> "call");
        ex.shutdown();
        return read + ":" + next + ":" + skipped + ":" + afterSkip + "|" + appended + "|"
                + f2.join() + ":" + f3.join() + ":" + f4.join() + ":" + f5.join() + ":" + f6.join()
                + ":" + submitted.isDone() + ":" + submitted2.get();
    }

    public static String main() throws Exception {
        return reflection() + "##" + ioAndConcurrency();
    }

    public static void main(String[] args) throws Exception {
        System.out.print(main());
    }
}
