#![no_std]

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    safe fn print(memory_offset: u64, size: u64);
}

use core::{cell::UnsafeCell, panic::PanicInfo};

#[panic_handler]
pub fn panic(info: &PanicInfo) -> ! {
    let msg: &str = info.message().as_str().unwrap_or_default();
    print(msg.as_ptr() as u64, size_of_val(msg) as u64);
    core::arch::wasm32::unreachable();
}

#[repr(transparent)]
struct BumpAllocator {
    next: core::cell::UnsafeCell<u64>,
}

unsafe impl Send for BumpAllocator {}
unsafe impl Sync for BumpAllocator {}

static ALLOCATOR: BumpAllocator = BumpAllocator {
    next: UnsafeCell::new(0),
};

#[unsafe(no_mangle)]
pub extern "C" fn init(_size: u64) -> i32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn alloc(size: u64, align: u64) -> u64 {
    let val = unsafe { &mut *ALLOCATOR.next.get() };

    let aligned_next = align_value(*val, align);
    let align_size = align_value(size, align);

    let offset = aligned_next + align_size;
    *val = offset;

    aligned_next
}

#[unsafe(no_mangle)]
pub extern "C" fn dealloc(_ptr: u64, _size: u64, _align: u64) {}

#[unsafe(no_mangle)]
pub extern "C" fn realloc(_ptr: u64, _size: u64, align: u64, new_size: u64) -> u64 {
    alloc(new_size, align)
}

fn align_value(n: u64, align: u64) -> u64 {
    (n + (align - 1)) & !(align - 1)
}
