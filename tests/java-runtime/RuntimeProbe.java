import java.io.InputStream;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.HexFormat;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.IntUnaryOperator;
import java.util.jar.JarFile;

public final class RuntimeProbe {
    private static native int nativeRoundTrip(int value);

    public static int callback(int value) {
        return value * 3;
    }

    private static void check(boolean condition, String name) {
        if (!condition) {
            throw new AssertionError(name);
        }
        System.out.println("PASS " + name);
    }

    public static String run(String directory) throws Throwable {
        Path root = Path.of(directory);
        check(Runtime.version().feature() >= 26, "java-version-26-classfiles");
        check(System.getProperty("java.vm.name").contains("Zero"), "zero-interpreter");
        check(String.class.getMethod("substring", int.class).invoke("fabric", 3).equals("ric"), "reflection");
        IntUnaryOperator lambda = value -> value + 7;
        check(lambda.applyAsInt(5) == 12, "lambda");
        var method = MethodHandles.lookup().findVirtual(String.class, "substring",
                MethodType.methodType(String.class, int.class));
        check(((String) method.invokeExact("bridge", 2)).equals("idge"), "method-handle");
        AtomicInteger count = new AtomicInteger();
        Thread worker = new Thread(() -> count.set(lambda.applyAsInt(10)), "java-probe");
        worker.start();
        worker.join(10000);
        check(!worker.isAlive() && count.get() == 17, "thread");
        check(nativeRoundTrip(14) == 43, "jni-native-java-native");
        Path payload = root.resolve("ProbePayload.jar");
        try (var loader = new URLClassLoader(new java.net.URL[]{payload.toUri().toURL()},
                ClassLoader.getPlatformClassLoader())) {
            Class<?> plugin = Class.forName("ProbePayload", true, loader);
            check(plugin.getMethod("value").invoke(null).equals("dynamic-jar-ok"), "dynamic-jar-classloader");
        }
        try (JarFile jar = new JarFile(payload.toFile());
             InputStream stream = jar.getInputStream(jar.getJarEntry("probe.txt"))) {
            check(new String(stream.readAllBytes(), StandardCharsets.UTF_8).equals("jar-resource-ok"), "jar-zip-read");
        }
        Path file = root.resolve("standard-library.txt");
        Files.writeString(file, "abc", StandardCharsets.UTF_8);
        byte[] hash = MessageDigest.getInstance("SHA-256").digest(Files.readAllBytes(file));
        check(HexFormat.of().formatHex(hash).equals(
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"), "files-sha256");
        try {
            Integer.parseInt("java-probe-invalid");
            throw new AssertionError("exception propagation");
        } catch (NumberFormatException expected) {
            check(expected.getMessage().contains("java-probe-invalid"), "java-exception");
        }
        return "PASS runtime probe (11 checks), " + Runtime.version();
    }
}
