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
    safe fn local_buffer_read(
        local_buffer_id: usize,
        buffer_offset: usize,
        size: usize,
        return_value_addr: usize,
    );
    safe fn local_buffer_write(
        local_buffer_id: usize,
        buffer_offset: usize,
        size: usize,
        value_addr: usize,
    );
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
    let mut a: u8 = 99;
    buffer_read(1, 0x1000, 1, (&raw mut a) as usize);
    print_byte(a as usize);

    let la = b'L';
    local_buffer_write(0, 0, 1, &raw const la as usize);
    let mut le: u8 = b'P';
    local_buffer_read(0, 0, 1, &raw const le as usize);
    print_byte(le as usize);

    // Write 'O' instead of '0' to see when the guest switches to the spare.
    let b = b'O';
    buffer_write(0, 0, 1, &raw const b as usize);
}
