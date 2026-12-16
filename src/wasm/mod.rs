use wasmtime::{Config, Engine};

pub(crate) mod guests;
pub mod hooks;
pub(crate) mod modules;

pub static ENGINE: spin::Once<Engine> = spin::Once::new();

pub fn init_engine() {
    let mut config = Config::default();
    let stack_bytes = 64 * 1024;
    config.max_wasm_stack(stack_bytes);
    config.memory_reservation(0);
    config.memory_guard_size(0);
    config.memory_reservation_for_growth(0);
    config.signals_based_traps(false);
    config.memory_init_cow(false);
    ENGINE.call_once(|| {
        Engine::new(&config).expect("[FATAL][MODULES]: failed to create wasm engine")
    });
}
