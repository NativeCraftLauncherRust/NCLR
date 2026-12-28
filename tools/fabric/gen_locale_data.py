#!/usr/bin/env python3
"""Regenerate the JDK 25 available-locale table.

Output: `port/hzr-java-runtime/src/locale_names.bin`.

Layout (big-endian, matching `DataOutputStream`):
  `LCN1`, locale count (u32), locale strings (u16 length + UTF-8 bytes),
  DateFormatSymbols order count (u32), u16 indices into the locale list.
"""
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT_PATH = ROOT / "port/hzr-java-runtime/src/locale_names.bin"

JAVA_SOURCE = r"""
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.text.DateFormatSymbols;
import java.util.*;

public class GenLocales {
    public static void main(String[] args) throws Exception {
        Locale[] locales = Locale.getAvailableLocales();
        Locale[] dfs = DateFormatSymbols.getAvailableLocales();
        Map<String, Integer> index = new HashMap<>();
        for (int i = 0; i < locales.length; i++) {
            index.put(locales[i].toString(), i);
        }
        try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(args[0])))) {
            out.writeBytes("LCN1");
            out.writeInt(locales.length);
            for (Locale locale : locales) writeString(out, locale.toString());
            out.writeInt(dfs.length);
            for (Locale locale : dfs) {
                Integer i = index.get(locale.toString());
                if (i == null) throw new IllegalStateException("missing locale " + locale);
                out.writeShort(i);
            }
        }
        System.out.println("locales=" + locales.length + " dfs=" + dfs.length);
    }

    static void writeString(DataOutputStream out, String s) throws IOException {
        byte[] b = s.getBytes(StandardCharsets.UTF_8);
        if (b.length >= 65536) throw new IllegalStateException("string too long");
        out.writeShort(b.length);
        out.write(b);
    }
}
"""


def main() -> None:
    with tempfile.TemporaryDirectory() as temp:
        source = Path(temp) / "GenLocales.java"
        source.write_text(JAVA_SOURCE, encoding="utf-8")
        subprocess.run(["javac", str(source)], check=True)
        subprocess.run(
            ["java", "-cp", temp, "GenLocales", str(OUT_PATH)],
            check=True,
            stderr=subprocess.DEVNULL,
        )


if __name__ == "__main__":
    main()
