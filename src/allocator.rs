use core::{
    alloc::{GlobalAlloc, Layout},
    sync::atomic::{AtomicUsize, Ordering},
};

use crate::{
    arch::{Cpu, HardwareInterface},
    trace,
};

pub const HYPERVISOR_ALLOCATOR_ID: usize = 0;
pub const WASM_RUNTIME_ALLOCATOR_ID: usize = 1;

// TwoStageAllocator uses wasm_runtime_allocator for internal runtime operations
// and hypervisor_allocator for hypervisor operations.
struct TwoStageAllocator<const N: usize, const O: usize> {
    wasm_runtime_alloc: emballoc::Allocator<N>,
    hypervisor_alloc_start: AtomicUsize,
    hypervisor_alloc_end: AtomicUsize,
}

impl<const N: usize, const O: usize> TwoStageAllocator<N, O> {
    fn address_from_offet(&self, offset: u64) -> usize {
        self.hypervisor_alloc_start.load(Ordering::Acquire) + (offset as usize)
    }
    fn offset_of_address(&self, ptr: usize) -> usize {
        ptr.checked_sub(self.hypervisor_alloc_start.load(Ordering::Acquire))
            .expect("[CRITICAL][ALLOCATOR]: base address and offset sum overflows")
    }
}

impl<const N: usize, const O: usize> TwoStageAllocator<N, O> {
    const fn new() -> Self {
        Self {
            wasm_runtime_alloc: emballoc::Allocator::new(),
            hypervisor_alloc_start: AtomicUsize::new(0),
            hypervisor_alloc_end: AtomicUsize::new(0),
        }
    }
    pub fn init_hypervisor_allocator(&self, heap_start_addr: usize, heap_end_addr: usize) {
        // Initialize the main allocator.
        crate::wasm::modules::Allocator::alloc_init((heap_end_addr - heap_start_addr) as u64);

        self.hypervisor_alloc_start
            .store(heap_start_addr, Ordering::Release);
        self.hypervisor_alloc_end
            .store(heap_end_addr, Ordering::Release);

        crate::HARTS
            .iter()
            .for_each(|hart| hart.switch_to_hypervisor_alloc());
    }
}

unsafe impl<const N: usize, const O: usize> GlobalAlloc for TwoStageAllocator<N, O> {
    // Allocate using the allocator specified by allocator_id.
    unsafe fn alloc(&self, layout: core::alloc::Layout) -> *mut u8 {
        let hart_id = Cpu::read_hart_id();
        let hart = &crate::HARTS[hart_id];
        let allocator_id = hart.allocator_id.load(Ordering::Acquire);
        if allocator_id == HYPERVISOR_ALLOCATOR_ID {
            let ptr = self.address_from_offet(crate::wasm::modules::Allocator::alloc(
                layout.size() as u64,
                layout.align() as u64,
            )) as *mut u8;
            trace!(
                "[ALLOCATOR]: page was allocated by hypervisor_allocator:
base_addr: {ptr:#p}
size: {}",
                layout.size()
            );
            ptr
        } else {
            let ptr = unsafe { self.wasm_runtime_alloc.alloc(layout) };
            trace!("[ALLOCATOR]: page was allocated by wasm_runtime_allocator: ({ptr:#p})");
            ptr
        }
    }
    // Deallocate using the same allocator that allocated the memory.
    unsafe fn dealloc(&self, ptr: *mut u8, layout: core::alloc::Layout) {
        if ptr.addr() >= self.hypervisor_alloc_start.load(Ordering::Acquire)
            && ptr.addr() < self.hypervisor_alloc_end.load(Ordering::Acquire)
        {
            crate::wasm::modules::Allocator::dealloc(
                self.offset_of_address(ptr as usize) as u64,
                layout.size() as u64,
                layout.align() as u64,
            );
            trace!(
                "[ALLOCATOR]: deallocated chunk using hypersieve_allocator:
base_addr: {ptr:#p}
size: {}",
                layout.size()
            );
        } else {
            unsafe { self.wasm_runtime_alloc.dealloc(ptr, layout) };
            trace!(
                "[ALLOCATOR]: deallocated chunk using wasm_runtime_allocator:
base_addr: {ptr:#p}
size: {}",
                layout.size()
            );
        }
    }
    // Reallocate using the same allocator that allocated the memory.
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if ptr.addr() >= self.hypervisor_alloc_start.load(Ordering::Acquire)
            && ptr.addr() < self.hypervisor_alloc_end.load(Ordering::Acquire)
        {
            let new_ptr = crate::wasm::modules::Allocator::realloc(
                self.offset_of_address(ptr as usize) as u64,
                layout.size() as u64,
                layout.align() as u64,
                new_size.try_into().expect(
                    "[CRITICAL][ALLOCATOR]: tried to reallocate region which new size is bigger than 4GiB",
                ),
            ) as *mut u8;
            trace!(
                "[ALLOCATOR]: reallocated chunk using hypervisor_allocator:
old base_addr: {ptr:#p}
old size: {}
new base_addr: {new_ptr:#p}
new size: {new_size}",
                layout.size()
            );
            new_ptr
        } else {
            let new_ptr = unsafe { self.wasm_runtime_alloc.realloc(ptr, layout, new_size) };
            trace!(
                "[ALLOCATOR]: reallocated chunk using wasm_runtime_allocator:
old base_addr: {ptr:#p}
old size: {:#x}
new base_addr: {new_ptr:#p}
new size: {new_size}",
                layout.size()
            );
            new_ptr
        }
    }
}

const WASM_ALLOCATOR_HEAP_SIZE: usize = 1024 * 1024 * 15; // 15 MiBs

#[global_allocator]
static GLOBAL_ALLOCATOR: TwoStageAllocator<WASM_ALLOCATOR_HEAP_SIZE, 32> = TwoStageAllocator::new();

pub fn alloc_pages(len: usize, align_kibs: usize) -> *mut u8 {
    let align = align_kibs * 1024;
    let aligned_len = (len + (align - 1)) & !(align - 1);
    let layout = core::alloc::Layout::from_size_align(aligned_len, align)
        .expect("[FATAL][ALLOCATOR]: invalid layout parameters");
    unsafe { GLOBAL_ALLOCATOR.alloc(layout) }
}

unsafe extern "C" {
    pub static __heap_start: u8;
    pub static __heap_end: u8;
}

pub fn init_hypervisor_allocator() {
    let heap_start_addr: usize = (&raw const __heap_start) as usize;
    let heap_end_addr: usize = (&raw const __heap_end) as usize;

    GLOBAL_ALLOCATOR.init_hypervisor_allocator(heap_start_addr, heap_end_addr);
}

pub fn alloc_from_size_align(size: usize, align: usize) -> *mut u8 {
    let aligned_len = (size + (align - 1)) & !(align - 1);
    let layout = core::alloc::Layout::from_size_align(aligned_len, align)
        .expect("[FATAL][ALLOCATOR]: invalid layout parameters");
    unsafe { GLOBAL_ALLOCATOR.alloc(layout) }
}
