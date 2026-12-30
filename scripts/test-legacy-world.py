#!/usr/bin/env python3
"""Exercise unmodified Ice and Fire and/or Twilight Forest packages with a debug client.

Place the bundled ios/wasm-std directory beside the client as horizon-wasm-std.
Supply a fresh output directory. The world, logs and control replies are retained.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import time


def request(endpoint, line):
    info = json.loads(endpoint.read_text())
    with socket.create_connection(("127.0.0.1", info["port"]), timeout=60) as conn:
        with conn.makefile("rb") as stream:
            conn.sendall(("auth " + info["token"] + "\n").encode())
            if not json.loads(stream.readline())["ok"]:
                raise RuntimeError("Control authentication failed")
            conn.sendall((line + "\n").encode())
            return json.loads(stream.readline())


def exercise(send, args, reload):
    if send("screen")["screen"] != "playing":
        raise RuntimeError("Expected the playing screen")
    if args.ice:
        dragon = "@e[type=iceandfire:fire_dragon,sort=nearest,limit=1]"
        if not reload:
            send("command summon iceandfire:fire_dragon ~3 ~2 ~")
            send("command setblock -533 67 66 iceandfire:lectern")
            time.sleep(1)
        values = {}
        for attr in ("scale", "armor", "step_height", "max_health", "attack_damage", "movement_speed"):
            reply = send(f"command attribute {dragon} minecraft:{attr} base get")
            if not re.search(r" is [0-9.]+$", reply["chat"][0]):
                raise RuntimeError(reply)
            values[attr] = float(reply["chat"][0].rsplit(" ", 1)[1])
        saved = args.out / "attributes.json"
        if not reload:
            saved.write_text(json.dumps(values))
        elif values != json.loads(saved.read_text()):
            raise RuntimeError(f"Dragon attributes changed on reload: {values}, see {saved}")
        for key in ("iceandfire:scribe", "#minecraft:acquirable_job_site"):
            reply = send(f"command locate poi {key}")
            if not any("iceandfire:scribe" in s and " is at " in s for s in reply["chat"]):
                raise RuntimeError(reply)
    if args.twilight:
        horn = "twilightforest:crumble_horn"
        if reload:
            if not any(slot and slot.get("item") == horn for slot in send("inventory")["hotbar"]):
                raise RuntimeError("Horn missing after world reload")
            return
        send("command fill -539 99 61 -531 99 75 minecraft:stone")
        send("command tp @s -535 100 66")
        time.sleep(1)
        send(f"give {horn} 1")
        time.sleep(1)
        if send(f"select {horn}")["held"]["item"] != horn:
            raise RuntimeError("Could not equip the horn")
        volume = "-537 100 67 -534 102 70"
        for _ in range(3):
            send(f"command fill {volume} minecraft:cobblestone")
            time.sleep(0.7)
            send("look 0 0")
            send("mouse right down")
            time.sleep(3.8)
            send("mouse right up")
            time.sleep(0.7)
            result = send(f"command fill {volume} minecraft:glass replace minecraft:gravel")
            if any(re.search(r"filled [1-9]", s) for s in result["chat"]):
                break
        else:
            raise RuntimeError("No gravel after three uses of the crumble horn")


def run(args, phase):
    home, game = args.out / "home", args.out / "game"
    endpoint = args.out / (phase + ".sock")
    log = args.out / (phase + ".log")
    command = [
        args.client.resolve(), "--headless", "--control", "--control-socket", endpoint,
        "--home", home, "--game-dir", game, "--resources", args.resources.resolve(),
        "--world", "Legacy", "--seed", "1234", "--creative", "--render-distance", "2",
        "--no-pause", "--timeout-seconds", "1000",
    ]
    env = dict(os.environ, HORIZON_HOME=str(home), NCLR_TEST_WASM_COMPAT="1")
    with log.open("wb") as output, (args.out / (phase + ".jsonl")).open("w") as record:
        def send(line):
            result = request(endpoint, line)
            print(json.dumps([line, result]), file=record, flush=True)
            if result.get("ok") is False or result.get("error"):
                raise RuntimeError((line, result))
            return result

        proc = subprocess.Popen(command, cwd=args.out, env=env, stdout=output, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 900
            while time.monotonic() < deadline and proc.poll() is None:
                time.sleep(2)
                if endpoint.exists():
                    state = send("status")
                    if state["screen"] == "playing" and state["ticks"] > 3:
                        break
            else:
                raise RuntimeError(f"World load failed, see {log}")
            exercise(send, args, phase == "reload")
            send("save")
            time.sleep(2)
            send("quit")
            if proc.wait(timeout=150):
                raise RuntimeError(f"Abnormal exit, see {log}")
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=30)
    for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
        if any(s in line for s in ("wasm refusal:", "attribute refused", "panicked at",
                                   "damage tag twilightforest:breaks_lich_shields has unresolved",
                                   "Couldn't load tag minecraft:acquirable_job_site ",
                                   "Couldn't load tag iceandfire:pattern_item/",
                                   "Couldn't load tag twilightforest:in_twilight ",
                                   "Couldn't load tag twilightforest:allows_magic_map_charting ",
                                   "Couldn't load tag twilightforest:moon_dial_indeterminate ")):
            raise RuntimeError(line)
    print(phase, "passed", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("client", "resources", "out", "ice", "twilight"):
        parser.add_argument("--" + name, type=Path, required=name not in ("ice", "twilight"))
    args = parser.parse_args()
    if not (args.ice or args.twilight):
        parser.error("Supply --ice and/or --twilight")
    args.out = args.out.resolve()
    args.out.mkdir(parents=True)
    (args.out / "home").mkdir()
    mods = args.out / "game" / "horizon-mods"
    mods.mkdir(parents=True)
    with (mods.parent / "horizon-mods.txt").open("w") as enabled:
        for name, path in (("iceandfire", args.ice), ("twilightforest", args.twilight)):
            if path:
                shutil.copyfile(path, mods / path.name)
                print(f"mod.{name}:true", file=enabled)
    for phase in ("create", "reload"):
        run(args, phase)


if __name__ == "__main__":
    main()
