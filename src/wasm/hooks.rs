use core::{alloc::Layout, sync::atomic::AtomicPtr};

use crate::arch::{Cpu, HardwareInterface};

const PAGE_SIZE: usize = 4096;
static WASM_TLS_FOR_HART: [[AtomicPtr<u8>; 2]; crate::HART_COUNT] =
    [const { [const { AtomicPtr::new(core::ptr::null_mut()) }; 2] }; crate::HART_COUNT];

#[unsafe(no_mangle)]
pub extern "C" fn wasmtime_tls_get(slot: usize) -> *mut u8 {
    WASM_TLS_FOR_HART[Cpu::read_hart_id()][slot].load(core::sync::atomic::Ordering::Acquire)
}

#[unsafe(no_mangle)]
pub extern "C" fn wasmtime_tls_set(slot: usize, ptr: *mut u8) {
    WASM_TLS_FOR_HART[Cpu::read_hart_id()][slot].store(ptr, core::sync::atomic::Ordering::Release);
}

#[unsafe(no_mangle)]
pub extern "C" fn wasmtime_mmap_new(size: usize, prot_flags: usize, ret: *mut *mut u8) -> i32 {
    let layout = if let Ok(layout) = Layout::from_size_align(size, 4096) {
        layout
    } else {
        return 1;
    };

    let ptr = unsafe { alloc::alloc::alloc_zeroed(layout) };
    if ptr.is_null() {
        return -1;
    }

    unsafe {
        *ret = ptr;
    }

    0
}

#[unsafe(no_mangle)]
pub extern "C" fn wasmtime_munmap(size: usize, ptr: *mut u8) -> i32 {
    let layout = if let Ok(layout) = Layout::from_size_align(size, 4096) {
        layout
    } else {
        return 1;
    };

    unsafe {
        alloc::alloc::dealloc(ptr, layout);
    }

    0
}

#[unsafe(no_mangle)]
pub extern "C" fn wasmtime_memory_image_new(
    _src: *const u8,
    _len: usize,
    ret: *mut *mut u8,
) -> i32 {
    unsafe {
        *ret = core::ptr::null_mut();
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn wasmtime_memory_image_map_at(
    _image: *mut core::ffi::c_void,
    _addr: *mut u8,
    _len: usize,
) -> i32 {
    -1
}

#[unsafe(no_mangle)]
pub extern "C" fn wasmtime_memory_image_free(_image: *mut core::ffi::c_void) {}

#[unsafe(no_mangle)]
pub extern "C" fn wasmtime_page_size() -> usize {
    PAGE_SIZE
}

#[unsafe(no_mangle)]
pub extern "C" fn wasmtime_mprotect(base_ptr: *mut u8, size: usize, prot_flags: usize) -> i32 {
    // TODO: implement wasmtime_mprotect function.
    0
}
