#![no_std]

pub(crate) mod allocator;
pub(crate) mod arch;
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
    arch::uart::global_uart_init();

    HartFunctions::hart_configure();
    Cpu::store_hart_id(hart_id);

    assert_eq!(
        hypersieve_abi::HART_COUNT,
        HartFunctions::count_harts(),
        "[FATAL][CONFIG]: The 'hart-count' property in configuration does not match the actual number of harts."
    );

    wasm::init_engine();

    wasm::modules::init_wasm_modules();

    wasm::guests::init_wasm_guests();
    allocator::init_hypervisor_allocator();
    guest::initialize_guests();

    // Start all other harts if available.
    HartFunctions::start_harts(hart_id);

    multihart::jump_in_guest(hart_id);
}

#[doc(hidden)]
pub fn print_and_wfi(info: &core::panic::PanicInfo) -> ! {
    println!("{}", info);
    loop {
        arch::Cpu::wait_for_interrupt();
    }
}
