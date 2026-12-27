import sys
"""Route both tables through one generation, keeping all wire definitions intact."""
import hashlib
from pathlib import Path

PINS = {'runtime.rs': ('4044b8deb2642ed8b49b75d31bb3e562f7a712cd19b0d0d597d5f695c06e1936', '47087505f59913ba2c24d7bfdffae8cebfa80313dea72173704f08489760c656'), 'parts/shared.rs': ('a844be1b09a813f8af828a7eb82a642d4803545d98292de8a4b453f9096397d8', '3490866dc7a5f8c9f8078f0c5adbabeffca5d84a75cbe61fdafd925484211a67'), 'parts/registration_access.rs': ('c0c0a1e798ff679a759901d509264b206b1c715d67b3a6ac01199554bfd52b78', '81e29d65e58cd906bbcb0e93e5be6cf8532ccb065bf8a8b6d86747b66ea5a55b')}

def install(vocab):
    _install_tables(vocab)
    # The pinned upstream patch predates per-frame camera and HUD callbacks.
    contract = Path(vocab).parents[2] / "abi/nclr-wire-contract.json"
    if contract.exists():
        key = '"crates/horizon-mod-vocab/src/runtime.rs": "'
        old = key + "0e71044f56304d99a6b6d16b859e6d893f22e2f4c003c07b3ffc4c7fe9a2ce34"
        new = key + PINS["runtime.rs"][1]
        text = contract.read_text(encoding="utf8")
        if text.count(old) == 1:
            contract.write_bytes(text.replace(old, new).encode())
        elif text.count(new) != 1:
            raise ValueError("unexpected session runtime contract")

def _install_tables(vocab):
    for name, (before, after) in PINS.items():
        path = Path(vocab) / name
        src = path.read_text(encoding="utf8")
        digest = hashlib.sha256(src.encode()).hexdigest()
        if digest == after:
            continue
        if name == "runtime.rs" and digest in ("0e71044f56304d99a6b6d16b859e6d893f22e2f4c003c07b3ffc4c7fe9a2ce34", "6ffdf0e3946f64725e02dc3a2ace33cae9c9ebce16e285630d08f4f9949e3e2b"):
            start = src.index("// Legacy mod APIs lend static references.")
            end = src.index("pub use session_tables::Switch as ParkedModSwitch;") + len("pub use session_tables::Switch as ParkedModSwitch;")
            src = src[:start] + Path(__file__).with_name("session_tables.rs").read_text(encoding="utf8").rstrip() + src[end:]
            if hashlib.sha256(src.encode()).hexdigest() != after:
                raise ValueError("unexpected previous switch table")
            path.write_bytes(src.encode())
            continue
        if digest != before:
            if name == "parts/registration_access.rs":
                if "if INSTALLED.set(" in src:
                    src = src.replace("if INSTALLED.set(", "if crate::runtime::session_tables::active().parts.set(")
                    path.write_bytes(src.encode())
                if "active().parts.set(" in src:
                    continue
            raise ValueError("unexpected Horizon table source " + name)
        if name == "runtime.rs":
            src = src.replace("pub(crate) static MODS: OnceLock<Installed> = OnceLock::new();",
                              Path(__file__).with_name("session_tables.rs").read_text(encoding="utf8"))
            src = src.replace("MODS.get()", "session_tables::active().hooks.get()").replace(
                "TEST_session_tables::active().hooks.get()", "TEST_MODS.get()")
            src = src.replace("assert!(MODS.set(", "assert!(session_tables::active().hooks.set(")
        elif name == "parts/shared.rs":
            src = src.replace("pub(crate) static INSTALLED: OnceLock<Installed> = OnceLock::new();\n", "")
            src = src.replace("INSTALLED.get()", "crate::runtime::session_tables::parts()")
        else:
            src = src.replace("if INSTALLED.set(", "if crate::runtime::session_tables::active().parts.set(")
        if hashlib.sha256(src.encode()).hexdigest() != after:
            raise ValueError("unexpected session dispatch changes " + name)
        path.write_bytes(src.encode())
