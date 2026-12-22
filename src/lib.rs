#![no_std]

pub(crate) mod allocator;
pub(crate) mod arch;
pub(crate) mod debug;
pub(crate) mod guest;
pub(crate) mod handle_trap;
pub(crate) mod ipc;
pub(crate) mod multihart;
pub(crate) mod vcpu_functions;
pub(crate) mod wasm;

extern crate alloc;

// Include files created by the build script.
include!(concat!(codegen_out_dir!(), "/guest_constants.rs"));
include!(concat!(codegen_out_dir!(), "/wasm_guest_constants.rs"));
include!(concat!(codegen_out_dir!(), "/hart_constants.rs"));
include!(concat!(codegen_out_dir!(), "/guest_specific_routines.rs"));
include!(concat!(codegen_out_dir!(), "/module_mappings.rs"));

use crate::{
    arch::{Cpu, HardwareInterface, HartFunctions, HartInterface, extension_routines},
    guest::Guest,
};
use hypersieve_codegen::codegen_out_dir;

pub fn run(hart_id: usize) -> ! {
    if hypersieve_abi::LOG_LEVEL != 0 {
        arch::uart::global_uart_init();
    }

    info!("[UART]: uart initialized");

    HartFunctions::hart_configure();
    Cpu::store_hart_id(hart_id);

    info!("[MULTIHART]: main hart configured");

    assert_eq!(
        hypersieve_abi::HART_COUNT,
        HartFunctions::count_harts(),
        "[FATAL][CONFIG]: The 'hart-count' property in configuration does not match the actual number of harts."
    );

    wasm::init_engine();

    info!("[MODULES]: Wasm engine initialized");

    wasm::modules::init_wasm_modules();

    info!("[MODULES]: Wasm modules initialized");

    wasm::guests::init_wasm_guests();

    info!("[GUESTS]: Wasm guests initialized");

    allocator::init_hypervisor_allocator();

    info!("[ALLOCATOR]: hypervisor allocator initialized; switched from boot allocator");

    guest::initialize_guests();

    info!("[GUESTS]: native guests initialized");

    // Start all other harts if available.
    HartFunctions::start_harts(hart_id);

    info!("[MULTIHART]: other harts configured and started");

    multihart::jump_in_guest(hart_id);
}

#[doc(hidden)]
pub fn print_and_wfi(info: &core::panic::PanicInfo) -> ! {
    if hypersieve_abi::LOG_LEVEL != 0 {
        println!("{}", info);
    }

    loop {
        arch::Cpu::wait_for_interrupt();
    }
}
