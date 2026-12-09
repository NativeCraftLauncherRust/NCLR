#!/usr/bin/env python3
"""Build the standalone device probe from an existing OpenJDK Zero build."""

import argparse
import hashlib
import plistlib
import shutil
import subprocess
import tempfile
import zipfile
from pathlib import Path


def run(*command):
    subprocess.run([str(value) for value in command], check=True)


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--jdk-build", type=Path, required=True)
parser.add_argument("--libffi", type=Path, required=True)
parser.add_argument("--host-jdk", type=Path, required=True)
parser.add_argument("--profile", type=Path, required=True)
parser.add_argument("--identity", required=True)
parser.add_argument("--bundle-id", required=True)
parser.add_argument("--version", required=True)
parser.add_argument("--output", type=Path, required=True)
args = parser.parse_args()
source = Path(__file__).resolve().parent
for required in ["jdk/modules/java.base/java/lang/Object.class",
                 "jdk/conf/security/java.security", "jdk/lib/tzdb.dat"]:
    if not (args.jdk_build / required).is_file():
        raise SystemExit(f"Missing {required}, build java.base-copy and java.base-gendata first")
args.output.mkdir(parents=True, exist_ok=True)
app = args.output / "NCLRJavaProbe.app"
if app.exists():
    raise SystemExit(f"Choose a fresh output directory, app already exists at {app}")
app.mkdir()
runtime = app / "lib"
shutil.copytree(args.jdk_build / "jdk/modules/java.base", runtime / "modules/java.base")
shutil.copytree(args.jdk_build / "jdk/conf", runtime / "conf")
shutil.copytree(args.jdk_build / "jdk/lib", runtime / "lib")
shutil.copyfile(args.profile, app / "embedded.mobileprovision")
info = {
    "CFBundleDevelopmentRegion": "en",
    "CFBundleExecutable": "NCLRJavaProbe",
    "CFBundleIdentifier": args.bundle_id,
    "CFBundleInfoDictionaryVersion": "6.0",
    "CFBundleName": "NCLR Java Runtime Probe",
    "CFBundlePackageType": "APPL",
    "CFBundleShortVersionString": "0.1",
    "CFBundleVersion": args.version,
    "LSRequiresIPhoneOS": True,
    "MinimumOSVersion": "15.0",
    "UIDeviceFamily": [1, 2],
    "UIFileSharingEnabled": True,
    "UIApplicationSceneManifest": {
        "UIApplicationSupportsMultipleScenes": False,
        "UISceneConfigurations": {
            "UIWindowSceneSessionRoleApplication": [{
                "UISceneConfigurationName": "Probe",
                "UISceneDelegateClassName": "ProbeSceneDelegate",
            }],
        },
    },
}
(app / "Info.plist").write_bytes(plistlib.dumps(info))
with tempfile.TemporaryDirectory(prefix="nclr-java-build-") as temporary:
    work = Path(temporary)
    classes = work / "classes"
    payload = work / "payload"
    run(args.host_jdk / "bin/javac", "-d", classes, source / "RuntimeProbe.java")
    run(args.host_jdk / "bin/jar", "cf", app / "RuntimeProbe.jar", "-C", classes, ".")
    run(args.host_jdk / "bin/javac", "-d", payload, source / "ProbePayload.java")
    (payload / "probe.txt").write_text("jar-resource-ok")
    run(args.host_jdk / "bin/jar", "cf", app / "ProbePayload.jar", "-C", payload, ".")
    sdk = subprocess.check_output(["xcrun", "--sdk", "iphoneos", "--show-sdk-path"], text=True).strip()
    libraries = args.jdk_build / "images/static-libs/lib"
    command = [
        "xcrun", "clang", "-target", "arm64-apple-ios15.0", "-isysroot", sdk,
        "-fobjc-arc", "-O2", "-g", "-I" + str(args.jdk_build / "jdk/include"),
        "-I" + str(args.jdk_build / "jdk/include/ios"),
        source / "main.m", "-o", app / "NCLRJavaProbe", libraries / "zero/libjvm.a",
    ]
    # HotSpot resolves these static library entry points with dlsym at runtime.
    for name in ["java", "zip", "net", "nio", "jimage"]:
        command.append("-Wl,-force_load," + str(libraries / f"lib{name}.a"))
    command += [args.libffi, "-framework", "UIKit", "-framework", "Foundation",
                "-framework", "Security", "-framework", "CoreFoundation",
                "-lz", "-lc++", "-Wl,-export_dynamic"]
    run(*command)
    symbols = subprocess.check_output(["nm", "-g", str(app / "NCLRJavaProbe")], text=True)
    for symbol in ["JNI_CreateJavaVM", "JIMAGE_Open", "JIMAGE_Close", "JIMAGE_FindResource",
                   "JIMAGE_GetResource", "ZIP_Open", "JNI_OnLoad_java", "JNI_OnLoad_zip",
                   "JNI_OnLoad_net", "JNI_OnLoad_nio", "OBJC_CLASS_$_ProbeSceneDelegate"]:
        if not any(line.endswith(" _" + symbol) and " U " not in line for line in symbols.splitlines()):
            raise SystemExit(f"Missing static runtime symbol {symbol}")
    profile = plistlib.loads(subprocess.check_output(["security", "cms", "-D", "-i", str(args.profile)]))
    entitlements = profile["Entitlements"]
    expected = entitlements["com.apple.developer.team-identifier"] + "." + args.bundle_id
    if entitlements["application-identifier"] != expected:
        raise SystemExit("Provisioning profile must match the requested bundle ID")
    signing = work / "entitlements.plist"
    signing.write_bytes(plistlib.dumps(entitlements))
    run("codesign", "--force", "--sign", args.identity, "--entitlements", signing, app)
    run("codesign", "--verify", "--deep", "--strict", app)
ipa = args.output / f"NCLR-Java-Zero-Probe-iOS15-{args.version}.ipa"
with zipfile.ZipFile(ipa, "w", compression=zipfile.ZIP_DEFLATED) as archive:
    for file in sorted(app.rglob("*")):
        if file.is_file():
            archive.write(file, Path("Payload") / app.name / file.relative_to(app))
with zipfile.ZipFile(ipa) as archive:
    if archive.testzip() is not None:
        raise SystemExit("IPA compression validation failed")
with ipa.open("rb") as handle:
    digest = hashlib.file_digest(handle, "sha256").hexdigest()
(args.output / "SHA256SUMS").write_text(f"{digest}  {ipa.name}\n")
print(app)
print(ipa)
