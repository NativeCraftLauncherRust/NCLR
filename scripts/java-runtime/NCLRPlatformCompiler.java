import java.io.IOException;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.List;
import javax.tools.StandardLocation;
import javax.tools.ToolProvider;

/** Compiles the bundled bridge platform sources against the player's verified game files. */
public final class NCLRPlatformCompiler {
    private NCLRPlatformCompiler() {}

    public static void compile(String source, String[] classPath, String output) throws IOException {
        compile(Path.of(source), Arrays.stream(classPath).map(Path::of).toList(), Path.of(output));
    }

    // The caller owns these paths. The source tree must come from the app bundle,
    // and classOutput must be a private staging directory, never an installed cache.
    public static void compile(Path sourceRoot, List<Path> classPath, Path classOutput) throws IOException {
        var compiler = ToolProvider.getSystemJavaCompiler();
        if (compiler == null) throw new IOException("The jdk.compiler module is unavailable");
        if (!Files.isDirectory(classOutput)) throw new IOException("Missing compiler staging directory");
        List<Path> sources;
        try (var tree = Files.walk(sourceRoot)) {
            sources = tree.filter(path -> Files.isRegularFile(path) && path.toString().endsWith(".java"))
                          .sorted().toList();
        }
        if (sources.isEmpty()) throw new IOException("No bundled bridge sources");
        try (var manager = compiler.getStandardFileManager(null, null, StandardCharsets.UTF_8)) {
            manager.setLocationFromPaths(StandardLocation.CLASS_PATH, classPath);
            manager.setLocationFromPaths(StandardLocation.CLASS_OUTPUT, List.of(classOutput));
            manager.setLocationFromPaths(StandardLocation.SOURCE_PATH, List.of());
            var options = List.of("-proc:none", "-implicit:none", "-g:none");
            var diagnostics = new StringWriter();
            if (!compiler.getTask(diagnostics, manager, null, options, null,
                                  manager.getJavaFileObjectsFromPaths(sources)).call()) {
                throw new IOException("Bridge compile failed:\n" + diagnostics);
            }
        }
    }
}
