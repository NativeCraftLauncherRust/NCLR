from pathlib import Path
import shutil

def install(api):
    path = api / "load_state.rs"
    src = path.read_text(encoding="utf8")
    if 'include!("mod_inventory.rs");' not in src:
        for old, new in [
            ("use std::sync::{Arc, OnceLock};", "use std::sync::Arc;"),
            ("static PACKAGES: OnceLock<Arc<[PackageInfo]>> = OnceLock::new();", 'include!("mod_inventory.rs");'),
            ("static REGISTRATION_DATA: OnceLock<RegistrationData> = OnceLock::new();", ""),
            ("PACKAGES.set(inventory(native, content).into()).is_ok()", "set_packages(inventory(native, content).into())"),
            ("let _ = PACKAGES.set(packages.into());", "let _ = set_packages(packages.into());"),
            ("REGISTRATION_DATA.set(data).is_ok()", "set_registration(data)"),
            ("REGISTRATION_DATA.get().cloned()", "INVENTORY.read().unwrap().registration.clone()"),
            ("PACKAGES.get().cloned()", "INVENTORY.read().unwrap().packages.clone()"),
        ]:
            if src.count(old) != 1:
                raise ValueError("review changed mod inventory: " + old)
            src = src.replace(old, new)
    private = api / "__private.rs"
    body = private.read_text(encoding="utf8")
    anchor = "pub use crate::load_state::{install_packages, install_registration_data};"
    if "stage_inventory" not in body:
        if body.count(anchor) != 1:
            raise ValueError("review changed mod host exports")
        body = body.replace(anchor, anchor + "\n#[doc(hidden)]\npub use crate::load_state::{PendingInventory, stage_inventory};")
    body = body.replace("PendingInventory, stage_inventory};", "PendingInventory, stage_inventory, stage_registration};")
    shutil.copyfile(Path(__file__).with_name("mod_inventory.rs"), api/"mod_inventory.rs")
    path.write_bytes(src.encode())
    private.write_bytes(body.encode())
