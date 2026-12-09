# Java runtime device probe

Last reviewed 2026-12-09

This standalone UIKit app runs `RuntimeProbe.jar` in a statically linked OpenJDK Zero VM. It checks Java 26 classfiles, reflection, lambdas, MethodHandle, Java threads, JNI callbacks, loading another JAR from Documents, ZIP resources, files, SHA-256 and exception propagation. Logs are available in Documents through file sharing.

The tested OpenJDK Mobile source is `c13417aa36f8f44755d0984b58aa735d0b41f233`. Its runtime reports `28-internal`, while the probe JARs are compiled by JDK 26. The existing device build includes the ARM64 Zero WX state definitions required by that source revision. OpenJDK iOS Tools is pinned to `2f0a489b48cdb13901185be051004f7a9c23bf14`.

Build the standard library resources in the existing OpenJDK source checkout before packaging.

```sh
make CONF=ios15-aarch64-zero-release java.base-copy java.base-gendata
```

Build the probe from the NCLR repository, using an existing Zero static build, its matching libffi, a host JDK 26 and a provisioning profile matching the requested bundle ID.

```sh
python3 tests/java-runtime/build.py \
  --jdk-build /path/to/mobile/build/ios15-aarch64-zero-release \
  --libffi /path/to/libffi.a \
  --host-jdk /path/to/jdk-26/Contents/Home \
  --profile /path/to/embedded.mobileprovision \
  --identity 'Apple Development signing identity' \
  --bundle-id your.provisioned.bundle.id \
  --version 20261209.3 \
  --output /path/to/fresh-output-directory
```

`build.py` writes a signed App, an IPA and `SHA256SUMS`. It retains the native class libraries and their exported symbols because HotSpot finds JIMAGE, ZIP and JNI library entry points through `dlsym`. The current iOS port derives the exploded runtime home from the executable directory plus `lib`, so the standard library classes and configuration are packaged under that directory.

The scene manifest names `ProbeSceneDelegate`, which attaches a `UIWindow` to the supplied `UIWindowScene`. The app delegate retains the probe controller so reconnecting its scene reuses the current JVM. A missing native entry point is reported before JVM creation. Both standard streams use the same open file description to preserve diagnostics in order.

Build `20261209.3` was installed from the final IPA on an iPad running iPadOS 27.2.1. All 11 checks passed with `debugger=false`, and the process remained running after completion. The earlier startup crash had a UIKit scene lifecycle assertion. Following that repair, device diagnostics exposed missing static entry points and an inconsistent Java home, both covered by the final device run.

The final IPA contains 7,471 files verified against the signed App. Its signature and ZIP integrity passed, and both Mach-O and Info.plist retain minimum iOS 15.0. Minimum-version device acceptance and Fabric integration remain pending. Runtime device logs accompany the private release.
