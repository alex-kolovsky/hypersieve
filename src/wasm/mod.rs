use wasmi::{Config, Engine};

pub(crate) mod guests;
pub(crate) mod modules;

pub static ENGINE: spin::Once<Engine> = spin::Once::new();

pub fn init_engine() {
    let mut config = Config::default();
    config.set_max_cached_stacks(hypersieve_abi::HART_COUNT + 2);
    let stack_bytes = 64 * 1024;
    config.set_min_stack_height(stack_bytes);
    config.set_max_stack_height(stack_bytes);
    config.compilation_mode(wasmi::CompilationMode::Eager);
    ENGINE.call_once(|| Engine::new(&config));
}
