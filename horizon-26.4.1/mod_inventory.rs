// Startup still installs each value only once. A dormant host may stage a
// complete replacement, keeping the previous pair alive until renderer boot.
use std::sync::RwLock;

#[derive(Default)]
struct Inventory {
    packages: Option<Arc<[PackageInfo]>>,
    registration: Option<RegistrationData>,
    pending: bool,
}
static INVENTORY: RwLock<Inventory> = RwLock::new(Inventory {
    packages: None, registration: None, pending: false,
});

fn set_packages(packages: Arc<[PackageInfo]>) -> bool {
    let mut state = INVENTORY.write().unwrap();
    if state.packages.is_some() { return false; }
    state.packages = Some(packages);
    true
}

fn set_registration(data: RegistrationData) -> bool {
    let mut state = INVENTORY.write().unwrap();
    if state.registration.is_some() { return false; }
    state.registration = Some(data);
    true
}

#[must_use]
pub struct PendingInventory(Option<Inventory>);

impl PendingInventory {
    pub fn commit(mut self) {
        INVENTORY.write().unwrap().pending = false;
        self.0.take();
    }
}

impl Drop for PendingInventory {
    fn drop(&mut self) {
        if let Some(previous) = self.0.take() {
            let retired = std::mem::replace(&mut *INVENTORY.write().unwrap(), previous);
            drop(retired);
        }
    }
}

pub fn stage_inventory(packages: Arc<[PackageInfo]>, data: RegistrationData) -> Option<PendingInventory> {
    let mut state = INVENTORY.write().ok()?;
    if state.pending || state.registration.is_none() || state.packages.is_none() { return None; }
    let candidate = Inventory { packages: Some(packages), registration: Some(data), pending: true };
    Some(PendingInventory(Some(std::mem::replace(&mut *state, candidate))))
}

// An unchanged package set still needs the target directory, registry and settings.
pub fn stage_registration(data: RegistrationData) -> Option<PendingInventory> {
    let mut state = INVENTORY.write().ok()?;
    if state.pending || state.registration.is_none() { return None; }
    let packages = state.packages.clone()?;
    let candidate = Inventory { packages: Some(packages), registration: Some(data), pending: true };
    Some(PendingInventory(Some(std::mem::replace(&mut *state, candidate))))
}
