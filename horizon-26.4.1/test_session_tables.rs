mod parts {
    pub struct Installed(pub u32);
}
pub enum HookId { ClientTickPost, ClientTickPre, HudStatusLayout, ToastAdd, PlaySound, GuiRenderPost, ItemTooltip, CameraPose, CameraRoll, RenderGuiPre, RenderGuiPost, Register }
pub struct Hooks(&'static [Option<HookId>]);
impl Hooks { fn subscribed(&self) -> &[Option<HookId>] { self.0 } }
pub struct ModEntry { wasm: bool, hooks: Hooks }
pub type Mods = Vec<ModEntry>;
pub struct Installed { version: u32, mods: Mods }
impl Installed {
    fn new(mods: Mods) -> Self { Self { version: 779, mods } }
}
include!("session_tables.rs");

fn pair() -> (u32, u32) {
    let tables = session_tables::active();
    (tables.hooks.get().unwrap().version, session_tables::parts().unwrap().0)
}

fn install(version: u32) {
    let tables = session_tables::active();
    assert!(tables.hooks.set(Installed { version, mods: vec![] }).is_ok());
    assert!(tables.parts.set(parts::Installed(version)).is_ok());
}

#[test]
fn staged_tables_are_private_until_commit() {
    install(777);
    let original = session_tables::active();
    for _ in 0..20 {
        drop(ParkedModSwitch::begin().unwrap());
    }
    let partial = ParkedModSwitch::begin().unwrap();
    assert!(session_tables::active().hooks.set(Installed::new(vec![])).is_ok());
    assert!(!partial.commit());
    assert_eq!(pair(), (777, 777));
    let cancelled = ParkedModSwitch::begin().unwrap();
    install(779);
    drop(cancelled);
    assert_eq!(pair(), (777, 777));
    let guest = || vec![ModEntry { wasm: true, hooks: Hooks(&[Some(HookId::ToastAdd), Some(HookId::PlaySound), Some(HookId::CameraPose), Some(HookId::CameraRoll), Some(HookId::RenderGuiPre), Some(HookId::RenderGuiPost)]) }];
    assert!(ParkedModSwitch::callbacks(vec![ModEntry {
        wasm: true, hooks: Hooks(&[Some(HookId::Register)])
    }]).is_none());
    for invalid in [
        ModEntry { wasm: false, hooks: Hooks(&[Some(HookId::GuiRenderPost)]) },
        ModEntry { wasm: true, hooks: Hooks(&[None, Some(HookId::ItemTooltip)]) },
        ModEntry { wasm: true, hooks: Hooks(&[Some(HookId::CameraPose), Some(HookId::RenderGuiPost), Some(HookId::Register)]) },
        ModEntry { wasm: true, hooks: Hooks(&[]) },
    ] {
        assert!(ParkedModSwitch::callbacks(vec![invalid]).is_none());
        assert_eq!(pair(), (777, 777));
    }
    let trial = ParkedModSwitch::callbacks(guest()).unwrap();
    assert_eq!(pair(), (779, 777));
    assert_eq!(std::thread::spawn(pair).join().unwrap(), (777, 777));
    drop(trial);
    assert_eq!(pair(), (777, 777));
    assert!(ParkedModSwitch::callbacks(guest()).unwrap().commit());
    assert_eq!(pair(), (779, 777));
    let client = vec![ModEntry { wasm: true, hooks: Hooks(&[Some(HookId::GuiRenderPost), Some(HookId::ItemTooltip)]) }];
    assert!(ParkedModSwitch::accepts_callbacks(&client));
    for _ in 0..32 {
        let switch = ParkedModSwitch::callbacks(vec![]).unwrap();
        assert_eq!(pair(), (777, 777));
        assert!(ParkedModSwitch::callbacks(guest()).is_none());
        assert_eq!(std::thread::spawn(pair).join().unwrap(), (779, 777));
        drop(switch);
        assert_eq!(pair(), (779, 777));
    }
    assert!(ParkedModSwitch::callbacks(vec![]).unwrap().commit());
    assert_eq!(pair(), (777, 777));
    let mut old = 777;
    for version in [779, 777, 779] {
        let pending = ParkedModSwitch::begin().unwrap();
        assert!(ParkedModSwitch::begin().is_none());
        install(version);
        assert_eq!(pair(), (version, version));
        assert_eq!(std::thread::spawn(pair).join().unwrap().0, old);
        assert!(pending.commit());
        assert_eq!(std::thread::spawn(pair).join().unwrap(), (version, version));
        assert_eq!(original.hooks.get().unwrap().version, 777);
        old = version;
    }
    assert!(ParkedModSwitch::begin().is_none());
    assert!(ParkedModSwitch::callbacks(guest()).is_none());
    assert!(ParkedModSwitch::callbacks(vec![]).unwrap().commit());
    assert_eq!(pair(), (779, 779));
}
