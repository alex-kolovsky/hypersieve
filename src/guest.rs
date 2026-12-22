use hypersieve_abi::GuestInfo;

use crate::{
    GUESTS, MAX_ALIGNED_PASSTHROUGH_REGIONS_COUNT, MAX_ALLOWED_MMIO_REGIONS_COUNT,
    MAX_ALLOWED_SHARED_BUFFER_COUNT_PER_GUEST, MAX_SUPPORTED_HARTS_PER_GUEST, SHARED_BUFFERS,
    allocator::alloc_pages,
    arch::{GuestPageTableFunctions, GuestPageTableInterface, Vcpu, VcpuInterface},
    debug,
    ipc::{GuestType, SharedBufferInfo},
    trace,
};
use core::{cell::UnsafeCell, sync::atomic::Ordering};

#[derive(Debug)]
pub struct MemoryRegion {
    pub base_addr: u64,
    pub size: u64,
}

#[derive(Debug)]
pub struct MmioMemoryRegion {
    pub region: MemoryRegion,
    // The 'emulation_fn' is a pointer to the handler responsible for emulating access to this region.
    pub emulation_fn: Option<fn(crate::arch::PageFaultInfo)>,
}

pub struct Guest {
    pub info: GuestInfo,
    pub page_table: spin::Mutex<crate::arch::GuestPageTable>,
    pub entry_gpa: usize,
    pub vcpu_ptrs:
        spin::Mutex<[Option<&'static mut dyn VcpuInterface>; MAX_SUPPORTED_HARTS_PER_GUEST]>,
    pub vcpus: UnsafeCell<[Option<Vcpu>; MAX_SUPPORTED_HARTS_PER_GUEST]>,
    pub data: &'static [u8],
    pub aligned_passthrough_mmio_regions: [MmioMemoryRegion; MAX_ALIGNED_PASSTHROUGH_REGIONS_COUNT],
    pub allowed_mmio_memory_region: [MmioMemoryRegion; MAX_ALLOWED_MMIO_REGIONS_COUNT],
    pub guest_specific_trap_routine: fn(&mut Vcpu),
    pub guest_specific_ret_routine: fn(&mut Vcpu),
    pub guest_specific_switch_routine: fn(&mut Vcpu),
    pub shared_buffer_infos: [Option<SharedBufferInfo>; MAX_ALLOWED_SHARED_BUFFER_COUNT_PER_GUEST],
}

// The Guest struct is thread-safe if we never change Option::None
// to Option::Some or vice versa after waking the harts up.
unsafe impl Sync for Guest {}
unsafe impl Send for Guest {}

pub fn allocate_guest_memory(
    guest_entry_gpa: usize,
    image: &'static [u8],
) -> crate::arch::GuestPageTable {
    // Copy guest kernel to a guest memory buffer.
    let kernel_memory = alloc_pages(image.len(), 16);
    let dst = kernel_memory;
    let src = image.as_ptr();
    unsafe {
        core::ptr::copy_nonoverlapping(src, dst, image.len());
    }

    GuestPageTableFunctions::map_kernel(guest_entry_gpa, kernel_memory)
}

pub fn claim_vcpu_for_hart_if_available(guest_id: usize) -> bool {
    // Check if a guest is free. A guest is free if the active hart count
    // is less than the hart capacity. These values do not include assigned harts
    let guest = &GUESTS[guest_id];
    let is_free = guest.info.active_hart_count.try_update(
        Ordering::SeqCst,
        Ordering::SeqCst,
        |active_hart_count| {
            if active_hart_count < guest.info.hart_capacity {
                // Increment the active harts counter.
                Some(active_hart_count + 1)
            } else {
                None
            }
        },
    );

    trace!(
        "[GUEST]: claimed vcpu for non-assigned hart
new guest_id: {guest_id}"
    );

    is_free.is_ok()
}

pub fn claim_assigned_hart_slot_if_available(guest_id: usize) -> bool {
    // Check if a guest is free. A guest is free for a assigned hart if the active assigned hart count
    // is less than the assigned hart capacity. These values do not include assigned harts
    let guest = &GUESTS[guest_id];
    let is_free = guest.info.active_assigned_hart_count.try_update(
        Ordering::SeqCst,
        Ordering::SeqCst,
        |active_assigned_hart_count| {
            if active_assigned_hart_count < guest.info.assigned_hart_capacity {
                // Increment the active assigned harts counter.
                Some(active_assigned_hart_count + 1)
            } else {
                None
            }
        },
    );

    if is_free.is_ok() {
        trace!(
            "[GUEST]: claimed vcpu for assigned hart
new guest_id: {guest_id}"
        );
    }

    is_free.is_ok()
}

pub fn initialize_guests() {
    // Initialize all VCPUs (including those dedicated to assigned harts)
    // and map passthrough MMIO addresses in their page tables.
    for (guest_id, guest) in GUESTS.iter().enumerate() {
        let vcpus: *mut [Option<Vcpu>; MAX_SUPPORTED_HARTS_PER_GUEST] = guest.vcpus.get();

        let page_table = allocate_guest_memory(guest.entry_gpa, guest.data);

        for vcpu_id in 0..(guest.info.hart_capacity + guest.info.assigned_hart_capacity) {
            // Get the pointer to the first vCPU in guest.vcpus.
            let base_ptr: *mut Option<Vcpu> = vcpus as *mut Option<Vcpu>;

            // Get the vcpu pointer by its ID.
            let cur_vcpu: *mut Option<Vcpu> = unsafe { base_ptr.add(vcpu_id) };

            if let Some(vcpu_ref) = unsafe { &mut *cur_vcpu } {
                // Load the allocated vcpu instead of an empty slot into guest.vcpus[i].
                *vcpu_ref = Vcpu::new(guest.entry_gpa as u64, vcpu_id as u64);

                vcpu_ref.initialize_vcpu(&page_table, guest, vcpu_id);
            } else {
                unreachable!();
            }

            debug!("[GUEST]: initialized VCPU {vcpu_id} of the guest {guest_id}");
        }

        *guest.page_table.lock() = page_table;
    }

    // Initialize assigned hart VCPU pointers before booting the secondary cores.
    for hart in &crate::HARTS {
        for (i, guest_id_opt) in hart.guests.iter().enumerate() {
            if let Some(guest_id) = guest_id_opt {
                let guest = &GUESTS[*guest_id];
                let mut vcpu_ptrs = guest.vcpu_ptrs.lock();
                let assigned_guest_vcpus = hart.assigned_guest_vcpus.get();
                unsafe {
                    // First values of the vcpu_ptrs array are intended for assigned harts.
                    (*assigned_guest_vcpus)[i] = vcpu_ptrs[0].take();
                    // Clear the assigned hart VCPU pointers from
                    // the Guest struct to prevent other harts from using them.
                    (*vcpu_ptrs)[0] = None;
                    (*vcpu_ptrs).rotate_left(1);
                }

                debug!("[GUEST]: VCPU from the guest {guest_id} is took for the assigned hart");
            } else {
                break;
            }
        }
    }

    // Allocate and map shared buffers.
    for buffer in &SHARED_BUFFERS {
        // Allocate the buffer.
        let buffer_memory = alloc_pages(buffer.region.size as usize, 4);

        // Fill the buffer structure with a pointer to the allocated memory.
        buffer.ptr.call_once(|| {
            core::ptr::NonNull::new(buffer_memory)
                .expect("[FATAL][INIT]: failed to create NonNull object from the buffer pointer")
        });

        let buffer_size = buffer.region.size;
        let buffer_page_count = buffer_size >> 12;

        // If the guest is native, map buffer memory to its page table.
        if buffer.reader_guest_type == GuestType::Native {
            let reader_guest = &GUESTS[buffer.reader_guest_id];

            let reader_page_table = reader_guest.page_table.lock();

            // If the buffer takes more than one page, map each one in turn.
            for buffer_page_id in 0..buffer_page_count {
                // Get the page offset in bytes.
                let page_offset = buffer_page_id * 4096;

                // Map buffer with read-only access to the reader guest.
                reader_page_table.map(
                    buffer.region.base_addr + page_offset,
                    buffer_memory as u64 + page_offset,
                    GuestPageTableFunctions::read_flag() as u64,
                );
            }

            drop(reader_page_table);
        }

        // If the guest is native, map buffer memory to its page table.
        if buffer.writer_guest_type == GuestType::Native {
            let writer_guest = &GUESTS[buffer.writer_guest_id];

            // Map buffer to the writer guest.
            let writer_page_table = writer_guest.page_table.lock();

            // If the buffer takes more than one page, map each one in turn.
            for buffer_page_id in 0..buffer_page_count {
                // Get the page offset in bytes.
                let page_offset = buffer_page_id * 4096;

                // Map buffer to the writer guest.
                writer_page_table.map(
                    buffer.region.base_addr + page_offset,
                    buffer_memory as u64 + page_offset,
                    // Allow both read and write because it's impossible to allow only write.
                    GuestPageTableFunctions::write_flag() as u64
                        | GuestPageTableFunctions::read_flag() as u64,
                );
            }
            drop(writer_page_table);
        }
        debug!(
            "[GUEST]: shared buffer was allocated
base_addr: {:#p}
buffer_size: {buffer_size}
allocated page count: {buffer_page_count}
writer_guest_id: {},
reader_guest_id: {}",
            buffer_memory, buffer.writer_guest_id, buffer.reader_guest_id
        );
    }
}
