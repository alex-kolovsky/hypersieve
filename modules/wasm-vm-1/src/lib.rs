#![no_std]

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    safe fn buffer_read(
        buffer_id: usize,
        buffer_offset: usize,
        size: usize,
        return_value_addr: usize,
    );
    safe fn buffer_write(buffer_id: usize, buffer_offset: usize, size: usize, value_addr: usize);
    safe fn print_byte(byte: usize);
    safe fn print(memory_offset: u64, size: u64);
}

use core::panic::PanicInfo;

#[panic_handler]
pub fn panic(info: &PanicInfo) -> ! {
    let msg: &str = info.message().as_str().unwrap_or_default();
    print(msg.as_ptr() as u64, size_of_val(msg) as u64);
    core::arch::wasm32::unreachable();
}

#[unsafe(no_mangle)]
pub extern "C" fn entry() {
    // Prepare the output storage for the buffer read.
    let mut a: u8 = 99;

    // Read the buffer in this storage.
    buffer_read(1, 0x1000, 1, (&raw mut a) as usize);

    // Print the read letter.
    print_byte(a as usize);

    // Test buffer write function by writing '0' in the shared buffer with the local ID '0'.
    // The guest on the other side will print it on the screen.
    let b = b'0';
    buffer_write(0, 0, 1, &raw const b as usize);

    // Simulate a guest crash to trigger a module switch (to test the recovery logic).
    panic!();
}
