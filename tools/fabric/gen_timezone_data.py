#!/usr/bin/env python3
"""Regenerate the bounded timezone name table and Windows/IANA mapping tables.

Inputs:
  * JDK 25 `javac`/`java` for CLDR timezone display names.
  * CLDR `common/supplemental/windowsZones.xml`.
  * IANA tzdb `backward` (public domain).

Outputs under `port/hzr-java-runtime/src/`:
  * `timezone_names.bin`
  * `timezone_windows.rs`
"""
import argparse
import html
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = ROOT / "port/hzr-java-runtime/src"

JAVA_SOURCE = r"""
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.time.*;
import java.time.format.*;

public class GenNames {
    public static void main(String[] args) throws Exception {
        String outPath = args[0];
        String[] locales = {
            "ROOT",
            "en_US","en_GB","en_CA","en_AU","en_IN",
            "zh_CN","zh_TW","zh_HK","zh_SG",
            "ja_JP","ko_KR",
            "fr_FR","fr_CA","de_DE","de_AT","de_CH","it_IT","es_ES","es_MX","pt_BR","pt_PT",
            "ru_RU","uk_UA","pl_PL","nl_NL","sv_SE","da_DK","fi_FI","nb_NO","cs_CZ",
            "hu_HU","ro_RO","el_GR","tr_TR","ar_SA","he_IL","hi_IN","th_TH","vi_VN","id_ID","ms_MY","fil_PH"
        };
        String[] ids = TimeZone.getAvailableIDs();
        Arrays.sort(ids);
        LinkedHashMap<String, Integer> pool = new LinkedHashMap<>();
        List<String> strings = new ArrayList<>();
        int[][][] indices = new int[locales.length][ids.length][6];
        for (int li = 0; li < locales.length; li++) {
            Locale loc = locales[li].equals("ROOT")
                    ? Locale.ROOT
                    : Locale.forLanguageTag(locales[li].replace('_', '-'));
            for (int zi = 0; zi < ids.length; zi++) {
                TimeZone tz = TimeZone.getTimeZone(ids[zi]);
                int col = 0;
                for (int style : new int[]{0, 1}) {
                    for (boolean d : new boolean[]{false, true}) {
                        String s = tz.getDisplayName(d, style, loc);
                        Integer idx = pool.get(s);
                        if (idx == null) {
                            idx = strings.size();
                            pool.put(s, idx);
                            strings.add(s);
                        }
                        indices[li][zi][col++] = idx;
                    }
                }
                ZoneId zone;
                try {
                    zone = ZoneId.of(ids[zi]);
                } catch (Exception ex) {
                    zone = tz.toZoneId();
                }
                ZonedDateTime sample = ZonedDateTime.of(2024, 1, 1, 0, 0, 0, 0, zone);
                for (String pattern : new String[]{"vvvv", "v"}) {
                    String s;
                    try {
                        s = DateTimeFormatter.ofPattern(pattern, loc).format(sample);
                    } catch (Exception ex) {
                        s = tz.getDisplayName(false, pattern.length() > 1 ? 1 : 0, loc);
                    }
                    Integer idx = pool.get(s);
                    if (idx == null) {
                        idx = strings.size();
                        pool.put(s, idx);
                        strings.add(s);
                    }
                    indices[li][zi][col++] = idx;
                }
            }
        }
        if (strings.size() >= 65536) throw new IllegalStateException("too many strings: " + strings.size());
        for (String s : strings) {
            if (s.getBytes(StandardCharsets.UTF_8).length >= 65536) throw new IllegalStateException("string too long");
        }
        try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(outPath)))) {
            out.writeBytes("TZN1");
            out.writeShort(locales.length);
            out.writeShort(ids.length);
            out.writeInt(strings.size());
            for (String l : locales) writeString(out, l);
            for (String z : ids) writeString(out, z);
            for (String s : strings) writeString(out, s);
            for (int li = 0; li < locales.length; li++) {
                for (int zi = 0; zi < ids.length; zi++) {
                    for (int c = 0; c < 6; c++) out.writeShort(indices[li][zi][c]);
                }
            }
        }
        System.out.println("locales=" + locales.length + " zones=" + ids.length + " strings=" + strings.size());
    }
    static void writeString(DataOutputStream out, String s) throws IOException {
        byte[] b = s.getBytes(StandardCharsets.UTF_8);
        out.writeShort(b.length);
        out.write(b);
    }
}
"""


def generate_names(out_path: Path) -> None:
    with tempfile.TemporaryDirectory() as temp:
        source = Path(temp) / "GenNames.java"
        source.write_text(JAVA_SOURCE, encoding="utf-8")
        subprocess.run(["javac", str(source)], check=True)
        subprocess.run(
            ["java", "-cp", temp, "GenNames", str(out_path)],
            check=True,
            stderr=subprocess.DEVNULL,
        )


def rust_str(value: str) -> str:
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'


def generate_windows(windows_zones: Path, backward: Path, out_path: Path) -> None:
    xml = windows_zones.read_text(encoding="utf-8")
    entries = []
    for match in re.finditer(
        r'<mapZone\s+other="([^"]+)"\s+territory="([^"]+)"\s+type="([^"]+)"', xml
    ):
        win = html.unescape(match.group(1))
        territory = html.unescape(match.group(2))
        types = html.unescape(match.group(3)).split()
        if types:
            entries.append((win, territory, types))
    entries.sort(key=lambda entry: (entry[0], entry[1]))

    by_iana = {}
    for win, territory, types in entries:
        for iana in types:
            if iana not in by_iana or territory == "001":
                by_iana[iana] = win
    iana_to_win = sorted(by_iana.items())

    aliases = []
    for line in backward.read_text(encoding="utf-8").splitlines():
        line = line.split("#", 1)[0].strip()
        if not line.startswith("Link"):
            continue
        parts = line.split()
        if len(parts) >= 3:
            aliases.append((parts[2], parts[1]))
    aliases.sort()

    out = [
        "#![allow(dead_code)]",
        "//! Generated timezone mapping tables. Do not edit by hand.",
        "//!",
        "//! `WINDOWS_ZONES` comes from CLDR `common/supplemental/windowsZones.xml`;",
        "//! `IANA_ALIASES` comes from the public-domain IANA tzdb `backward` file.",
        "",
        "pub(crate) const WINDOWS_ZONES: &[(&str, &str, &str)] = &[",
    ]
    for win, territory, types in entries:
        out.append(f"    ({rust_str(win)}, {rust_str(territory)}, {rust_str(types[0])}),")
    out.append("];")
    out.append("")
    out.append("pub(crate) const IANA_TO_WINDOWS: &[(&str, &str)] = &[")
    for iana, win in iana_to_win:
        out.append(f"    ({rust_str(iana)}, {rust_str(win)}),")
    out.append("];")
    out.append("")
    out.append("pub(crate) const IANA_ALIASES: &[(&str, &str)] = &[")
    for alias, target in aliases:
        out.append(f"    ({rust_str(alias)}, {rust_str(target)}),")
    out.append("];")
    out.append("")
    out.append(
        """pub(crate) fn windows_to_iana(windows_id: &str, territory: &str) -> Option<&'static str> {
    let mut fallback = None;
    for &(win, terr, iana) in WINDOWS_ZONES {
        if win == windows_id {
            if terr == territory {
                return Some(iana);
            }
            if terr == "001" {
                fallback = Some(iana);
            }
        }
    }
    fallback
}

pub(crate) fn iana_to_windows(iana_id: &str) -> Option<&'static str> {
    if let Some(&(_, win)) = IANA_TO_WINDOWS.iter().find(|&&(id, _)| id == iana_id) {
        return Some(win);
    }
    let canonical = IANA_ALIASES
        .iter()
        .find(|&&(alias, _)| alias == iana_id)
        .map(|&(_, target)| target)?;
    IANA_TO_WINDOWS
        .iter()
        .find(|&&(id, _)| id == canonical)
        .map(|&(_, win)| win)
}
"""
    )
    out_path.write_text("\n".join(out), encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--windows-zones", type=Path, required=True)
    parser.add_argument("--backward", type=Path, required=True)
    parser.add_argument("--out-dir", type=Path, default=OUT_DIR)
    args = parser.parse_args()
    args.out_dir.mkdir(parents=True, exist_ok=True)
    generate_names(args.out_dir / "timezone_names.bin")
    generate_windows(
        args.windows_zones,
        args.backward,
        args.out_dir / "timezone_windows.rs",
    )


if __name__ == "__main__":
    main()
