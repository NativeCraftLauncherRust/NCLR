import javax.tools.ToolProvider;

public final class NCLRBridge {
    private NCLRBridge() {}

    private static native void nativeLog(String message);

    public static void bootstrap() {
        String version = Runtime.version().toString();
        String vm = System.getProperty("java.vm.name", "unknown");
        if (!vm.contains("Zero") || Runtime.version().feature() < 26) {
            throw new IllegalStateException("Expected OpenJDK Zero with Java 26 classfile support, got " + vm + " " + version);
        }
        if (ToolProvider.getSystemJavaCompiler() == null) {
            throw new IllegalStateException("The jdk.compiler module is unavailable");
        }
        nativeLog(vm + " " + version);
    }
}
