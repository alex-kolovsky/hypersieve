use wasmi::{Config, Engine};

pub(crate) mod guests;
pub(crate) mod modules;

pub static ENGINE: spin::Once<Engine> = spin::Once::new();

pub fn init_engine() {
    let mut config = Config::default();
    config.set_max_cached_stacks(hypersieve_abi::TOTAL_HART_CAPACITY + 2);
    ENGINE.call_once(|| Engine::new(&config));
}
