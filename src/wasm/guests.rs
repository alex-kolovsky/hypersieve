use core::ptr::copy_nonoverlapping;

use wasmtime::{AsContextMut, Caller, Instance, Linker, Store};

use crate::{
    MAX_ALLOWED_SHARED_BUFFER_COUNT_PER_GUEST, MAX_LOCAL_BUFFER_COUNT, debug,
    ipc::{SharedBufferInfo, SharedBufferPolicy},
    trace,
    wasm::modules::{WasmModule, WasmModuleInfo},
};

#[derive(Debug)]
pub struct LocalBufferMemoryRegion {
    ptr: *mut u8,
    size: usize,
}

#[derive(Debug)]
pub struct WasmGuest {
    pub shared_buffer_infos: [Option<SharedBufferInfo>; MAX_ALLOWED_SHARED_BUFFER_COUNT_PER_GUEST],
    pub module: spin::Mutex<Option<WasmModule<usize>>>,
    pub info: WasmModuleInfo,
    pub local_buffer_sizes: [usize; MAX_LOCAL_BUFFER_COUNT],
    pub local_buffers: spin::Once<[Option<LocalBufferMemoryRegion>; MAX_LOCAL_BUFFER_COUNT]>,
}

unsafe impl Sync for WasmGuest {}
unsafe impl Send for WasmGuest {}

pub fn init_wasm_guests() {
    for (wasm_guest_id, wasm_guest) in crate::WASM_GUESTS.iter().enumerate() {
        let mut wasm_guest_module_lock = wasm_guest.module.lock();
        *wasm_guest_module_lock = Some(WasmModule::new(
            wasm_guest.info.data,
            wasm_guest_id,
            wasm_guest.info.spare_module_data,
            init_wasm_guest_functions,
            wasm_guest.info.name,
        ));
        drop(wasm_guest_module_lock);

        let mut local_buffers: [Option<LocalBufferMemoryRegion>; MAX_LOCAL_BUFFER_COUNT] =
            [None; MAX_LOCAL_BUFFER_COUNT];

        for (local_buffer_id, local_buffer_size) in wasm_guest.local_buffer_sizes.iter().enumerate()
        {
            let buffer_ptr = crate::allocator::alloc_from_size_align(*local_buffer_size, 8);

            local_buffers[local_buffer_id] = Some(LocalBufferMemoryRegion {
                ptr: buffer_ptr,
                size: *local_buffer_size,
            });
        }

        wasm_guest.local_buffers.call_once(|| local_buffers);

        debug!(
            "[GUEST]: wasm guest initialized
wasm_guest_id: {wasm_guest_id}"
        );
    }
}

const BUFFER_TRANSWER_WRITE: bool = true;
const BUFFER_TRANSWER_READ: bool = false;

pub fn init_wasm_guest_functions(linker: &mut Linker<usize>) {
    linker
        .func_wrap("env", "print_byte", |_caller: Caller<'_, _>, b: u32| {
            crate::print!("{}", b as u8 as char);
        })
        .expect("[FATAL][MODULES]: failed to wrap a function");
    linker
        .func_wrap(
            "env",
            "buffer_write",
            buffer_transfer::<BUFFER_TRANSWER_WRITE>,
        )
        .expect("[FATAL][MODULES]: failed to wrap a function");
    linker
        .func_wrap(
            "env",
            "buffer_read",
            buffer_transfer::<BUFFER_TRANSWER_READ>,
        )
        .expect("[FATAL][MODULES]: failed to wrap a function");
    linker
        .func_wrap(
            "env",
            "local_buffer_write",
            local_buffer_transfer::<BUFFER_TRANSWER_WRITE>,
        )
        .expect("[FATAL][MODULES]: failed to wrap a function");
    linker
        .func_wrap(
            "env",
            "local_buffer_read",
            local_buffer_transfer::<BUFFER_TRANSWER_READ>,
        )
        .expect("[FATAL][MODULES]: failed to wrap a function");
    crate::wasm::modules::init_output_fn(linker);
}

pub fn run_wasm_guest(guest_id: usize) {
    trace!(
        "[GUEST]: starting wasm guest
wasm guest_id: {guest_id}"
    );
    let wasm_guest_module_lock = crate::WASM_GUESTS[guest_id].module.lock();
    let entry = wasm_guest_module_lock.as_ref().unwrap().name;

    drop(wasm_guest_module_lock);
    crate::wasm::modules::run_module::<()>(
        &crate::WASM_GUESTS[guest_id].module,
        |instance: Instance, store: &mut Store<usize>| {
            let function = instance
                .get_typed_func::<_, ()>(&mut *store, entry)
                .expect("[CRITICAL][MODULES]: failed to get a typed function");

            function.call(store, ())
        },
    );

    trace!(
        "[GUEST]: wasm guest execution finished
wasm guest_id: {guest_id}"
    );
}

fn buffer_transfer<const BUFFER_TRANSFER_ACTION: bool>(
    mut caller: Caller<'_, usize>,
    buffer_id: u32,
    buffer_offset: u32,
    size: u32,
    return_value_addr: u32,
) {
    // Extract Wasm guest id from the 'Store' which was filled at the initialization.
    let wasm_guest_id: usize = *caller.data();

    trace!(
        "[GUEST]: wasm guest is performing buffer transfer
transfer type: {}
guest_id: {wasm_guest_id}
buffer_id: {buffer_id}
buffer_offset: {buffer_offset:#x}
size of value: {size}
return_value_addr: {return_value_addr:#x}",
        if BUFFER_TRANSFER_ACTION == BUFFER_TRANSWER_WRITE {
            "write"
        } else {
            "read"
        }
    );

    let wasm_guest = &crate::WASM_GUESTS[wasm_guest_id];

    let local_buffer_info = &wasm_guest.shared_buffer_infos[buffer_id as usize]
        .as_ref()
        .expect("[CRITICAL][GUEST]: failed  to get the buffer global id by the local one");

    let global_buffer_id = local_buffer_info.global_id;

    let buffer = &crate::SHARED_BUFFERS[global_buffer_id];

    let buffer_size = buffer.region.size;

    // Obtain the required buffer region by adding the specified offset to the pointer.
    let buffer_region_ptr = (buffer
        .ptr
        .get()
        .expect("[CRITICAL][GUEST]: tried to write in the uninitialized buffer"))
    .as_ptr()
    .addr()
    .checked_add(buffer_offset as usize)
    .expect("[FATAL][GUEST]: buffer offset and base address sum overflows")
        as *mut u8;

    if buffer_offset + size > buffer_size as u32 {
        panic!("[CRITICAL][GUEST]: wasm guest tried to read the value which overflows the buffer")
    }

    // Get the entire memory of the Wasm guest slice.
    let memory: &mut [u8] = caller
        .get_export("memory")
        .expect("[CRITICAL][GUEST]: failed to export memory from the wasm guest")
        .into_memory()
        .expect("[CRITICAL][GUEST]: failed to transform Extern struct into Memory")
        .data_mut(caller.as_context_mut());

    // Access the required data region of the Wasm guest memory.
    let data = memory
        .get_mut((return_value_addr as usize)..(return_value_addr as usize + size as usize))
        .expect("[CRITICAL][GUEST]: failed to get the data on the wasm guest write");

    match BUFFER_TRANSFER_ACTION {
        // Requested action is write.
        BUFFER_TRANSWER_WRITE => unsafe {
            // Ensure that the guest is allowed to write into this buffer.
            if let SharedBufferPolicy::Read(_) = local_buffer_info.policy {
                panic!(
                    "[CRITICAL][GUEST]: Wasm guest tried to write in a buffer which it can only read"
                )
            }

            copy_nonoverlapping(data.as_ptr(), buffer_region_ptr, size as usize);
        },

        // Requested action is read.
        BUFFER_TRANSWER_READ => unsafe {
            copy_nonoverlapping(buffer_region_ptr, data.as_mut_ptr(), size as usize);
        },
    }
}

fn local_buffer_transfer<const BUFFER_TRANSFER_ACTION: bool>(
    mut caller: Caller<'_, usize>,
    local_buffer_id: u32,
    buffer_offset: u32,
    size: u32,
    return_value_addr: u32,
) {
    // Extract Wasm guest id from the 'Store' which was filled at the initialization.
    let wasm_guest_id: usize = *caller.data();

    let wasm_guest = &crate::WASM_GUESTS[wasm_guest_id];

    let buffer = &wasm_guest.local_buffers.get().expect(
        "[CRITICAL][GUESTS]: wasm guest without local buffers requested local buffer transfer",
    )[local_buffer_id as usize]
        .as_ref()
        .expect("[CRITICAL][GUESTS]: wasm guest requested local buffer that doesn't exist");

    let buffer_size = buffer.size;

    // Obtain the required buffer region by adding the specified offset to the pointer.
    let buffer_region_ptr = buffer
        .ptr
        .addr()
        .checked_add(buffer_offset as usize)
        .expect("[FATAL][GUEST]: buffer offset and base address sum overflows")
        as *mut u8;

    if buffer_offset + size > buffer_size as u32 {
        panic!("[CRITICAL][GUEST]: wasm guest tried to read the value which overflows the buffer")
    }

    // Get the entire memory of the Wasm guest slice.
    let memory: &mut [u8] = caller
        .get_export("memory")
        .expect("[CRITICAL][GUEST]: failed to export memory from the wasm guest")
        .into_memory()
        .expect("[CRITICAL][GUEST]: failed to transform Extern struct into Memory")
        .data_mut(caller.as_context_mut());

    // Access the required data region of the Wasm guest memory.
    let data = memory
        .get_mut((return_value_addr as usize)..(return_value_addr as usize + size as usize))
        .expect("[CRITICAL][GUEST]: failed to get the data on the wasm guest write");

    match BUFFER_TRANSFER_ACTION {
        // Requested action is write.
        BUFFER_TRANSWER_WRITE => unsafe {
            copy_nonoverlapping(data.as_ptr(), buffer_region_ptr, size as usize);
        },

        // Requested action is read.
        BUFFER_TRANSWER_READ => unsafe {
            copy_nonoverlapping(buffer_region_ptr, data.as_mut_ptr(), size as usize);
        },
    }
}
