"""Route both tables through one generation, keeping all wire definitions intact."""
import hashlib
from pathlib import Path

PINS = {'runtime.rs': ('4044b8deb2642ed8b49b75d31bb3e562f7a712cd19b0d0d597d5f695c06e1936', 'b8dac241db71dd07ef0ac294f963bca200ca9cc86b1866f5b9abcd8c571d037a'), 'parts/shared.rs': ('a844be1b09a813f8af828a7eb82a642d4803545d98292de8a4b453f9096397d8', '9ee42a0a395b4a7b34fb35e4038563b0cec3895a90acbaa26b558afe12df4c68'), 'parts/registration_access.rs': ('c0c0a1e798ff679a759901d509264b206b1c715d67b3a6ac01199554bfd52b78', '81e29d65e58cd906bbcb0e93e5be6cf8532ccb065bf8a8b6d86747b66ea5a55b')}

def install(vocab):
    for name, (before, after) in PINS.items():
        path = Path(vocab) / name
        src = path.read_text(encoding="utf8")
        digest = hashlib.sha256(src.encode()).hexdigest()
        if digest == after:
            continue
        if digest != before:
            raise ValueError("unexpected Horizon table source " + name)
        if name == "runtime.rs":
            src = src.replace("pub(crate) static MODS: OnceLock<Installed> = OnceLock::new();",
                              Path(__file__).with_name("session_tables.rs").read_text(encoding="utf8"))
            src = src.replace("MODS.get()", "session_tables::active().hooks.get()").replace(
                "TEST_session_tables::active().hooks.get()", "TEST_MODS.get()")
            src = src.replace("assert!(MODS.set(", "assert!(session_tables::active().hooks.set(")
        elif name == "parts/shared.rs":
            src = src.replace("pub(crate) static INSTALLED: OnceLock<Installed> = OnceLock::new();\n", "")
            src = src.replace("INSTALLED.get()", "crate::runtime::session_tables::active().parts.get()")
        else:
            src = src.replace("if INSTALLED.set(", "if crate::runtime::session_tables::active().parts.set(")
        if hashlib.sha256(src.encode()).hexdigest() != after:
            raise ValueError("unexpected session dispatch changes " + name)
        path.write_bytes(src.encode())
