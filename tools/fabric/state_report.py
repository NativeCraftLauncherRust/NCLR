#!/usr/bin/env python3
"""Pack the output of the 1.21.1 StateReport client entrypoint as local data."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import zipfile


def tables(path):
    blocks = {}
    for row in path.read_text().splitlines():
        name, _, count, properties = row.split("\t")
        props = {}
        for pair in properties.split():
            key, values = pair.split("=")
            domain = values.split(",")
            if key in props or len(set(domain)) != len(domain) or not 2 <= len(domain) <= 256:
                raise ValueError(f"Invalid domain for {name} {key}")
            props[key] = domain
        if (name in blocks or list(props) != sorted(props) or len(props) > 12
                or not 1 <= int(count) <= 4096 or math.prod(map(len, props.values())) != int(count)):
            raise ValueError(f"Invalid state layout for {name}")
        blocks[name] = props
    return blocks


def write_report(source, output, jars=None):
    blocks = tables(source)
    if sum(k.startswith("minecraft:") for k in blocks) != 1060:
        raise ValueError("Expected the 1.21.1 vanilla block prefix")
    report = {"protocol": 767, "blocks": blocks}
    if jars is not None:
        hashes = sorted(hashlib.sha256(p.read_bytes()).hexdigest() for p in jars.glob("*.jar")
                        if p.is_file() and not p.name.startswith("."))
        if not 1 <= len(hashes) <= 1024 or len(set(hashes)) != len(hashes):
            raise ValueError("Expected 1–1024 distinct original JARs")
        report["sources"] = hashes
    data = json.dumps(report, separators=(",", ":"),
                      sort_keys=True).encode()
    if len(data) > 2**20:
        raise ValueError("State report exceeds 1 MiB")
    owner = "state_report_" + hashlib.sha256(data).hexdigest()[:12]
    manifest = f'''id = "{owner}"
name = "Block state report (Fabric JAR)"
version = "1.0.0"
description = "Imported from a Fabric JAR state report (1.21.1)"
api = "0.2"
side = "both"
capabilities = ["registries"]
'''
    with zipfile.ZipFile(output, "x", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("horizon-mod.toml", manifest)
        archive.writestr(f"assets/{owner}/nclr/state_report.json", data)


def vanilla(source, output):
    blocks = tables(source)
    if len(blocks) != 1060 or sum(math.prod(map(len, p.values())) for p in blocks.values()) != 26684:
        raise ValueError("Expected unmodified vanilla 1.21.1")
    fields = source.with_name("vanilla-fields.txt").read_text().strip()
    rows = [name + " " + " ".join(k + "=" + ",".join(v) for k, v in props.items())
            for name, props in blocks.items()]
    output.write_text(fields + "\n\n" + "\n".join(r.rstrip() for r in rows) + "\n")


def exporter(classes, output):
    with zipfile.ZipFile(output, "x", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("fabric.mod.json", json.dumps({
            "schemaVersion": 1, "id": "nclr_state_report", "version": "1.0.0",
            "environment": "client", "depends": {"minecraft": "1.21.1"},
            "entrypoints": {"client": ["nclr.StateReport"]},
        }))
        archive.write(classes / "nclr/StateReport.class", "nclr/StateReport.class")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["pack", "vanilla", "exporter"])
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--jars", type=Path, help="bind the report to this exact set of original JARs")
    args = parser.parse_args()
    if args.jars is not None:
        if args.action != "pack":
            parser.error("--jars requires pack")
        write_report(args.source, args.output, args.jars)
    else:
        {"pack": write_report, "vanilla": vanilla, "exporter": exporter}[args.action](args.source, args.output)
