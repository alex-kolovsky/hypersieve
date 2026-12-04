use buddy_system_allocator::LockedHeap;
use core::{
    alloc::GlobalAlloc,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

// The TwoStageAllocator uses the simple init_allocator until Wasm modules initialization.
struct TwoStageAllocator<const N: usize, const O: usize> {
    init_alloc: emballoc::Allocator<N>,
    main_alloc: LockedHeap<O>,
    main_alloc_start: AtomicUsize,
    main_alloc_end: AtomicUsize,
    is_switched: AtomicBool,
}

impl<const N: usize, const O: usize> TwoStageAllocator<N, O> {
    const fn new() -> Self {
        Self {
            init_alloc: emballoc::Allocator::new(),
            main_alloc: LockedHeap::empty(),
            is_switched: AtomicBool::new(false),
            main_alloc_start: AtomicUsize::new(0),
            main_alloc_end: AtomicUsize::new(0),
        }
    }
    pub fn switch_to_main(&self, heap_start_addr: usize, heap_end_addr: usize) {
        let heap_size: usize = heap_end_addr - heap_start_addr;

        // Initialize the main allocator.
        unsafe {
            self.main_alloc.lock().init(heap_start_addr, heap_size);
        }
        self.main_alloc_start
            .store(heap_start_addr, Ordering::Release);
        self.main_alloc_end.store(heap_end_addr, Ordering::Release);

        self.is_switched.store(true, Ordering::Release);
    }
}

unsafe impl<const N: usize, const O: usize> GlobalAlloc for TwoStageAllocator<N, O> {
    unsafe fn alloc(&self, layout: core::alloc::Layout) -> *mut u8 {
        if self.is_switched.load(Ordering::Acquire) {
            unsafe { self.main_alloc.alloc(layout) }
        } else {
            unsafe { self.init_alloc.alloc(layout) }
        }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: core::alloc::Layout) {
        if ptr.addr() >= self.main_alloc_start.load(Ordering::Acquire)
            && ptr.addr() < self.main_alloc_end.load(Ordering::Acquire)
        {
            unsafe {
                self.main_alloc.dealloc(ptr, layout);
            }
        } else {
            unsafe {
                self.init_alloc.dealloc(ptr, layout);
            }
        }
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: TwoStageAllocator<WASM_SPACE_SIZE, 32> = TwoStageAllocator::new();

const WASM_SPACE_SIZE: usize = 1024 * 1024 * 6;

pub fn alloc_pages(len: usize, align_kibs: usize) -> *mut u8 {
    let align = align_kibs * 1024;
    let aligned_len = (len + (align - 1)) & !(align - 1);
    let layout = core::alloc::Layout::from_size_align(aligned_len, align)
        .expect("[FATAL][ALLOCATOR]: invalid layout parameters");
    unsafe { GLOBAL_ALLOCATOR.main_alloc.alloc_zeroed(layout) }
}

unsafe extern "C" {
    pub static __heap_start: u8;
    pub static __heap_end: u8;
}

pub fn init_main_allocator() {
    let heap_start_addr: usize = (&raw const __heap_start) as usize;
    let heap_end_addr: usize = (&raw const __heap_end) as usize;

    GLOBAL_ALLOCATOR.switch_to_main(heap_start_addr, heap_end_addr);
}
