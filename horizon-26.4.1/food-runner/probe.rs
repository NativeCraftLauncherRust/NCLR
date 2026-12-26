use crate::{dynamic_api, runtime};
use wasmtime::{Caller, Engine, Instance, Module, Store, Func, TypedFunc};

pub struct Probe(Store<()>, TypedFunc<(), i32>);
impl Probe {
    pub fn load(path: &std::path::Path) -> Self {
        let mut cfg = runtime::engine_config();
        cfg.consume_fuel(true);
        let engine = Engine::new(&cfg).unwrap();
        let module = Module::new(&engine, std::fs::read(path).unwrap()).unwrap();
        let mut store = Store::new(&engine, ());
        let imports: Vec<_> = module.imports().map(|import| {
            let name = import.name();
            match import.module() {
                "nclr_api" => Func::wrap(&mut store, dynamic_api::bind(name).unwrap()),
                "nclr_text" => {
                    let call = dynamic_api::bind_text(name).unwrap();
                    Func::wrap(&mut store, move |mut caller: Caller<'_, ()>, p:i32,n:i32,q:i32,cap:i32| {
                        let memory = caller.get_export("memory").unwrap().into_memory().unwrap();
                        dynamic_api::transfer(memory.data_mut(&mut caller),p,n,q,cap,&call)
                    })
                }
                _ => panic!("unexpected probe import"),
            }.into()
        }).collect();
        store.set_fuel(2000000).unwrap();
        let instance = Instance::new(&mut store, &module, &imports).unwrap();
        let probe = instance.get_typed_func(&mut store, "probe").unwrap();
        Self(store, probe)
    }
    pub fn check(&mut self, expected: i32) {
        self.0.set_fuel(10000).unwrap();
        assert_eq!(self.1.call(&mut self.0, ()).unwrap(), expected);
    }
}
