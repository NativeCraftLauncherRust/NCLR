"""Keep hook eligibility tied to the active dispatch table on the shared host."""
import hashlib
from pathlib import Path

ORIGINAL = "ddc2138b5db8f59e671d66ff0958ea1c38f08bb23abdc50bccfac2803d488f75"
REVIEWED = "4044b8deb2642ed8b49b75d31bb3e562f7a712cd19b0d0d597d5f695c06e1936"


def install(vocab):
    path = Path(vocab) / "runtime.rs"
    src = path.read_text(encoding="utf8")
    marker = "// NCLR: resolve listeners from the same table as dispatch."
    digest = hashlib.sha256(src.encode()).hexdigest()
    if digest in (REVIEWED, "6ffdf0e3946f64725e02dc3a2ace33cae9c9ebce16e285630d08f4f9949e3e2b", "0e71044f56304d99a6b6d16b859e6d893f22e2f4c003c07b3ffc4c7fe9a2ce34", "47087505f59913ba2c24d7bfdffae8cebfa80313dea72173704f08489760c656"):
        return
    if digest != ORIGINAL or src.count("LISTENED_BITS") != 4:
        raise ValueError("review Horizon hook cache before preparing the shared host")
    start = src.index('/// Per-hook "some installed mod subscribes')
    end = src.index("/// Install the process-wide", start)
    src = src[:start] + src[end:]
    start = src.index("        let installed = MODS.get().unwrap();")
    end = src.index("\n    }\n}", start)
    src = src[:start] + "        MODS.get().unwrap()" + src[end:]
    src = src.replace("""
            #[cfg(not(any(test, feature = "testing")))]
            LISTENED_BITS[hook].store(true, Ordering::Relaxed);""", "")
    start = src.index("\n", src.index("pub(crate) fn listened(hook:"))
    end = src.index("\n}", start)
    src = src[:start] + f"""
    {marker}
    patched(hook) || installed().is_some_and(|table| table.subscribers.contains_any(hook as usize))""" + src[end:]
    if "LISTENED_BITS" in src:
        raise ValueError("incomplete listener cache migration")
    if hashlib.sha256(src.encode()).hexdigest() != REVIEWED:
        raise ValueError("unexpected shared host dispatch changes")
    path.write_bytes(src.encode())
