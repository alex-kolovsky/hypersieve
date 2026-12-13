use core::ptr::copy_nonoverlapping;

use wasmi::{AsContextMut, Caller, Linker};

use crate::{ipc::SharedBufferPolicy, wasm::modules::WasmModule};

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
    }
}

pub fn init_wasm_guest_functions(linker: &mut Linker<usize>) {
    linker
        .func_wrap("env", "print_byte", |_caller: Caller<'_, _>, b: u32| {
            crate::print!("{}", b as u8 as char);
        })
        .expect("[FATAL][MODULES]: failed to wrap a function");
    linker
        .func_wrap("env", "buffer_write", buffer_transfer::<true>)
        .expect("[FATAL][MODULES]: failed to wrap a function");
    linker
        .func_wrap("env", "buffer_read", buffer_transfer::<false>)
        .expect("[FATAL][MODULES]: failed to wrap a function");
    crate::wasm::modules::init_output_fn(linker);
}

pub fn run_wasm_guest(guest_id: usize) {
    let mut wasm_guest_module_lock = crate::WASM_GUESTS[guest_id].module.lock();

    let mut panic_count = 0;
    // Subsequent loop iterations restore the Wasm guest if it will panic.
    loop {
        let mut module: WasmModule<usize> = wasm_guest_module_lock
            .take()
            .expect("[CRITICAL][MODULES]: failed to move module from the Mutex lock");

        let instance = &mut module.instance;
        let store = &mut module.store;

        let function = instance
            .get_typed_func::<_, ()>(&*store, module.name)
            .expect("[CRITICAL][MODULES]: failed to get a typed function}");

        let result = function.call(&mut *store, ());

        // Exit the loop if the guest did not panic; Otherwise, restore it.
        if result.is_ok() {
            *wasm_guest_module_lock = Some(module);
            drop(wasm_guest_module_lock);
            return;
        } else if let Err(cause) = result {
            *wasm_guest_module_lock = Some(module.recover(&mut panic_count, cause));
            panic_count += 1;
            continue;
        }
    }
}

fn buffer_transfer<const IS_WRITE: bool>(
    mut caller: Caller<'_, usize>,
    buffer_id: u32,
    buffer_offset: u32,
    size: u32,
    return_value_addr: u32,
) {
    // Extract Wasm guest id from the 'Store' which was filled at the initialization.
    let wasm_guest_id: usize = *caller.data();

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
    .wrapping_add(buffer_offset as usize);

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

    match IS_WRITE {
        // Requested action is write.
        true => unsafe {
            // Ensure that the guest is allowed to write into this buffer.
            if let SharedBufferPolicy::Read(_) = local_buffer_info.policy {
                panic!(
                    "[CRITICAL][GUEST]: Wasm guest tried to write in a buffer which it can only read"
                )
            }

            copy_nonoverlapping(data.as_ptr(), buffer_region_ptr, size as usize);
        },

        // Requested action is read.
        false => unsafe {
            copy_nonoverlapping(buffer_region_ptr, data.as_mut_ptr(), size as usize);
        },
    }
}
