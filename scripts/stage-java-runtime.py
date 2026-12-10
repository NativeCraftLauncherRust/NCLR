#!/usr/bin/env python3
"""Stage and verify the exploded Java home for statically linked iOS Zero."""
import argparse
import hashlib
import json
import shutil
import subprocess
import tempfile
import zipfile
from pathlib import Path


def run(*args):
    subprocess.run([str(arg) for arg in args], check=True)


# Fabric and Mojang's bootstrap resolve management and XML/logging classes.
# Keep the desktop classes available for linkage while the launcher uses headless mode.
MODULES = ("java.base", "java.compiler", "java.datatransfer", "java.desktop",
           "java.instrument", "java.logging", "java.management", "java.naming",
           "java.net.http", "java.prefs", "java.security.sasl", "java.sql",
           "java.sql.rowset", "java.transaction.xa", "java.xml", "java.xml.crypto",
           "jdk.charsets", "jdk.compiler", "jdk.crypto.ec", "jdk.internal.opt",
           "jdk.naming.dns", "jdk.unsupported", "jdk.zipfs")
RUNTIME_FILES = (
    "modules/java.base/java/lang/Object.class",
    "conf/security/java.security",
    "lib/jvm.cfg",
    "lib/tzdb.dat",
    *(f"modules/{module}/module-info.class" for module in MODULES),
)


def class_library(app):
    lib = app / "lib"
    for relative in RUNTIME_FILES:
        if not (lib / relative).is_file():
            raise ValueError(f"Missing Java runtime file: {lib / relative}")
    inventory = {}
    for path in sorted(lib.rglob("*")):
        if path.is_symlink():
            raise ValueError(f"Unexpected runtime symlink: {path}")
        if path.is_file():
            data = path.read_bytes()
            if data[:4] in (b"\xcf\xfa\xed\xfe", b"\xfe\xed\xfa\xcf", b"\x7fELF", b"!<ar"):
                raise ValueError(f"Unexpected native binary in Java resources: {path}")
            inventory[path.relative_to(lib).as_posix()] = hashlib.sha256(data).hexdigest()
    return hashlib.sha256(json.dumps(inventory, sort_keys=True).encode()).hexdigest()


def verify(app):
    runtime = app / "java-runtime"
    manifest = json.loads((runtime / "runtime-manifest.json").read_text())
    bootstrap = runtime / "NCLRBridge.jar"
    if manifest["runtime"] != "OpenJDK Zero" or manifest["java_classfile_target"] != 26:
        raise ValueError("Unexpected Java runtime identity")
    if manifest["modules"] != list(MODULES):
        raise ValueError("Unexpected Java module inventory")
    if manifest["bootstrap_sha256"] != hashlib.sha256(bootstrap.read_bytes()).hexdigest():
        raise ValueError("Java bootstrap JAR hash mismatch")
    if manifest["class_library_sha256"] != class_library(app):
        raise ValueError("Java class library inventory hash mismatch")
    with zipfile.ZipFile(bootstrap) as archive:
        for name in ("NCLRBridge.class", "NCLRPlatformCompiler.class"):
            if archive.read(name)[:8] != bytes.fromhex("cafebabe00000046"):
                raise ValueError(f"Unexpected classfile version: {name}")
    print("Java runtime resource verification passed")


parser = argparse.ArgumentParser()
parser.add_argument("--jdk-build", type=Path)
parser.add_argument("--host-jdk", type=Path)
parser.add_argument("--verify", action="store_true")
parser.add_argument("--app", type=Path, required=True)
args = parser.parse_args()

if args.verify:
    verify(args.app)
    raise SystemExit(0)
if not args.jdk_build or not args.host_jdk:
    parser.error("staging requires --jdk-build and --host-jdk")

jdk = args.jdk_build / "jdk"
for relative in RUNTIME_FILES:
    path = jdk / relative
    if not path.exists():
        # The mobile image leaves java.sql out: it comes from the same host build's jmods.
        module = relative.split("/")[1] if relative.startswith("modules/") else ""
        if module and (args.host_jdk / "jmods" / f"{module}.jmod").is_file():
            continue
        raise SystemExit("OpenJDK Zero build is missing " + str(path))

runtime = args.app / "java-runtime"
runtime.mkdir()
lib = args.app / "lib"
for module in MODULES:
    source = jdk / "modules" / module
    if source.is_dir():
        shutil.copytree(source, lib / "modules" / module,
                        ignore=shutil.ignore_patterns("_the.*"))
        continue
    jmod = args.host_jdk / "jmods" / f"{module}.jmod"
    if not jmod.is_file():
        raise SystemExit("Missing module " + module)
    destination = lib / "modules" / module
    with zipfile.ZipFile(jmod) as archive:
        for name in archive.namelist():
            if not name.startswith("classes/") or name.endswith("/"):
                continue
            target = destination / name[len("classes/"):]
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(archive.read(name))
shutil.copytree(jdk / "conf", lib / "conf", symlinks=False)
shutil.copytree(jdk / "lib", lib / "lib", symlinks=False)

source = Path(__file__).resolve().parent / "java-runtime"
with tempfile.TemporaryDirectory(prefix="nclr-java-bridge-") as temporary:
    classes = Path(temporary) / "classes"
    classes.mkdir()
    javac = args.host_jdk / "bin/javac"
    jar = args.host_jdk / "bin/jar"
    run(javac, "--release", "26", "-d", classes,
        source / "NCLRBridge.java", source / "NCLRPlatformCompiler.java")
    output = runtime / "NCLRBridge.jar"
    run(jar, "--create", "--file", output, "--date=2026-01-01T00:00:00Z",
        "-C", classes, ".")

manifest = {"runtime": "OpenJDK Zero", "java_classfile_target": 26,
            "bootstrap_jar": output.name, "modules": list(MODULES)}
manifest["bootstrap_sha256"] = hashlib.sha256(output.read_bytes()).hexdigest()
manifest["class_library_sha256"] = class_library(args.app)
(runtime / "runtime-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
verify(args.app)
