"""Brand generated client assets without renaming translation keys or resource IDs."""
import json
from pathlib import Path
import re
import sys


def display(key, value):
    if not isinstance(value, str) or re.search(r"copyright|©|Horizon contributors", value, re.I):
        return value
    if key == "horizon.plain.official":
        value = value.replace("playhorizon.dev", "nclauncher.top")
    return re.sub(r"(?<![a-zA-Z0-9_])Horizon(?![a-zA-Z0-9_])", "NCLR", value)


def brand(engine):
    crates = engine / "crates"
    assets = crates / "horizon-client/assets/horizon"
    icon = (Path(__file__).resolve().parents[1] / "ios/icons/NCLRMark.png").read_bytes()
    for path in (assets / "textures/gui/mark.png", crates / "horizon-theme/icons/horizon-64.png"):
        if path.read_bytes() != icon:
            path.write_bytes(icon)
    languages = assets / "lang"
    if not (languages / "en_us.json").is_file():
        raise FileNotFoundError(languages)
    for path in languages.glob("*.json"):
        # macOS stores resource forks beside files as AppleDouble entries on
        # filesystems that do not preserve extended attributes. They are not
        # language resources and begin with binary metadata rather than JSON.
        if path.name.startswith("._"):
            continue
        original = json.loads(path.read_bytes())
        branded = {key: display(key, value) for key, value in original.items()}
        if branded != original:
            path.write_bytes((json.dumps(branded, ensure_ascii=False, indent=2) + "\n").encode())


if __name__ == "__main__":
    brand(Path(sys.argv[1]))
