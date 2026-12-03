use wasmi::Engine;

pub(crate) mod guests;
pub(crate) mod modules;

pub static ENGINE: spin::Once<Engine> = spin::Once::new();

pub fn init_engine() {
    ENGINE.call_once(Engine::default);
}
