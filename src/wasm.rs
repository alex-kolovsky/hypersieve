use core::ptr::copy_nonoverlapping;

use wasmi::{AsContextMut, Caller, Engine, Instance, Linker, Module, Store};

use crate::ipc::SharedBufferPolicy;

#[derive(Debug)]
pub struct WasmModule<T>
where
    T: Clone,
{
    name: &'static str,
    instance: Instance,
    store: Store<T>,
    standard_store_value: T,
    linker: Linker<T>,
    module: Module,
    spare_wasm_module: Option<SpareWasmModule<T>>,
}

#[derive(Debug)]
pub struct WasmModuleInfo {
    pub name: &'static str,
    pub data: &'static [u8],
    pub spare_module_data: Option<&'static [u8]>,
}

#[derive(Debug)]
pub struct SpareWasmModule<T>
where
    T: Clone,
{
    instance: Instance,
    store: Store<T>,
    standard_store_value: T,
    linker: Linker<T>,
    module: Module,
    is_switched: bool,
}

impl<T> SpareWasmModule<T>
where
    T: Clone,
{
    fn into_wasm_module(
        self,
        wasm_module: Option<SpareWasmModule<T>>,
        name: &'static str,
    ) -> WasmModule<T> {
        WasmModule {
            name,
            instance: self.instance,
            store: self.store,
            standard_store_value: self.standard_store_value,
            linker: self.linker,
            module: self.module,
            spare_wasm_module: wasm_module,
        }
    }
}

impl<T> WasmModule<T>
where
    T: Clone,
{
    fn new(
        wasm: &[u8],
        store_value: T,
        spare_wasm_module_data: Option<&[u8]>,
        initialize_module_functions: fn(&mut Linker<T>),
        name: &'static str,
    ) -> Self {
        let engine = ENGINE
            .get()
            .expect("[FATAL][MODULES]: wasmi engine didn't initialize");
        let mut store = Store::new(engine, store_value.clone());

        // Create a Module struct from the raw .wasm data.
        let module = unsafe {
            Module::new_unchecked(engine, wasm)
                .expect(
                    "[FATAL][MODULES]: failed to create wasmi::Module: most likely it is '{name}' fails"
                )
        };

        let mut linker = <Linker<T>>::new(engine);
        initialize_module_functions(&mut linker);

        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .expect("[FATAL][MODULES]: failed to create an instance");

        let spare_wasm_module = spare_wasm_module_data.map(|data| {
            WasmModule::new(
                data,
                store_value.clone(),
                None,
                initialize_module_functions,
                name,
            )
            .into_spare_wasm_module(false)
        });

        Self {
            name,
            instance,
            store,
            standard_store_value: store_value,
            linker,
            module,
            spare_wasm_module,
        }
    }

    fn into_spare_wasm_module(self, is_switched: bool) -> SpareWasmModule<T> {
        SpareWasmModule {
            instance: self.instance,
            store: self.store,
            standard_store_value: self.standard_store_value,
            linker: self.linker,
            module: self.module,
            is_switched,
        }
    }
    fn switch_with_spare_module(mut self) -> Self {
        let module_name = self.name;
        let spare_module = self.spare_wasm_module.take().expect(
            "[CRITICAL][MODULES]: module that should have a spare, does not have such, module is destroyed"
        );

        let switched_module = self.into_spare_wasm_module(true);
        spare_module.into_wasm_module(Some(switched_module), module_name)
    }

    fn recover(mut self, panic_count: usize, cause: wasmi::Error) -> Self {
        match panic_count {
            // At the first panic of the module, simply reset its Store.
            0 => {
                crate::println!(
                    "[WARN][MODULES]: {} module '{}' panicked (1/3): {cause}",
                    self.spare_prefix(),
                    self.name
                );

                self.reset_store();
                self
            }
            // At the second - reset its Instance and Store.
            1 => {
                crate::println!(
                    "[WARN][MODULES]: {} module '{}' panicked (2/3): {cause}",
                    self.spare_prefix(),
                    self.name
                );

                self.reset_instance();
                self
            }
            // Replace the current module with the spare one on the third fault.
            2 => {
                if let Some(spare_wasm_module) = &self.spare_wasm_module {
                    if spare_wasm_module.is_switched {
                        // If even the spare module faulted, panic.
                        panic!(
                            "[CRITICAL][MODULES]: spare '{}' reached panic limit (3/3), module is destroyed: {cause}",
                            self.name
                        );
                    }

                    crate::println!(
                        "\n[ERROR][MODULES]: module '{}' panicked (3/3), switching to the spare module: {cause}",
                        self.name
                    );

                    self.switch_with_spare_module()
                } else {
                    // Panic on the third fault if module has no spare module configured.
                    panic!(
                        "[CRITICAL][MODULES]: '{}' reached panic limit (3/3), no spare module configured, module is destroyed: {cause}",
                        self.name
                    );
                }
            }
            _ => unreachable!(),
        }
    }
    #[inline(always)]
    fn reset_store(self: &mut WasmModule<T>) {
        let store = &mut self.store;

        // Reset only the Store structure data, not the structure itself, to avoid resetting the entire instance.
        let old_store: &mut T = store.data_mut();
        *old_store = self.standard_store_value.clone();
    }

    #[inline(always)]
    fn reset_instance(self: &mut WasmModule<T>) {
        self.reset_store();
        let mut store = &mut self.store;

        let old_instance = &mut self.instance;
        let instance = self
            .linker
            .instantiate_and_start(&mut store, &self.module)
            .expect(
                "[CRITICAL][MODULES]: failed to create an instance, while resetting it on the module panic, module is destroyed"
            );

        *old_instance = instance;
    }

    fn spare_prefix(&self) -> &'static str {
        if let Some(ref spare) = self.spare_wasm_module
            && spare.is_switched
        {
            "spare"
        } else {
            ""
        }
    }
}

pub static ENGINE: spin::Once<Engine> = spin::Once::new();
pub static CLAIM_GUEST_MODULE: spin::Mutex<Option<WasmModule<u32>>> = spin::Mutex::new(None);
pub static CLAIM_ASSIGNED_GUEST_MODULE: spin::Mutex<Option<WasmModule<u32>>> =
    spin::Mutex::new(None);

pub fn init_engine() {
    ENGINE.call_once(Engine::default);
}

pub fn init_wasm_guests() {
    for (wasm_guest_id, wasm_guest) in crate::WASM_GUESTS.iter().enumerate() {
        let mut wasm_guest_module_lock = wasm_guest.module.lock();
        *wasm_guest_module_lock = Some(WasmModule::new(
            wasm_guest.info.data,
            wasm_guest_id,
            None,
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
}

pub fn init_wasm_modules() {
    let mut claim_assigned_guest = CLAIM_ASSIGNED_GUEST_MODULE.lock();
    *claim_assigned_guest = Some(WasmModule::new(
        crate::CLAIM_ASSIGNED_GUEST_MODULE_WASM.data,
        0u32,
        crate::CLAIM_ASSIGNED_GUEST_MODULE_WASM.spare_module_data,
        init_claim_assigned_guest_module,
        "claim_assigned_guest",
    ));
    drop(claim_assigned_guest);

    let mut claim_guest = CLAIM_GUEST_MODULE.lock();
    *claim_guest = Some(WasmModule::new(
        crate::CLAIM_GUEST_MODULE_WASM.data,
        0u32,
        crate::CLAIM_GUEST_MODULE_WASM.spare_module_data,
        init_claim_guest_module,
        "claim_guest",
    ));
    drop(claim_guest);
}

fn init_claim_guest_module(linker: &mut Linker<u32>) {
    linker
        .func_wrap(
            "env",
            "claim_vcpu_for_hart_if_available",
            |_caller: Caller<'_, u32>, guest_id: u32| -> u32 {
                crate::guest::claim_vcpu_for_hart_if_available(guest_id as usize) as u32
            },
        )
        .expect("[FATAL][MODULES]: failed to wrap a function");
}

fn init_claim_assigned_guest_module(linker: &mut Linker<u32>) {
    linker
        .func_wrap(
            "env",
            "claim_assigned_hart_slot_if_available",
            |_caller: Caller<'_, u32>, guest_id: u32| -> u32 {
                crate::guest::claim_assigned_hart_slot_if_available(guest_id as usize) as u32
            },
        )
        .expect("[FATAL][MODULES]: failed to wrap a function");
}

pub struct Modules;

impl Modules {
    pub fn claim_guest(guest_id: usize) -> u32 {
        let mut module_lock = CLAIM_GUEST_MODULE.lock();

        let mut panic_count = 0;
        // Subsequent loop iterations restore the module if it will panic.
        loop {
            let mut module: WasmModule<u32> = module_lock
                .take()
                .expect("[CRITICAL][MODULES]: failed to move module from the Mutex lock");
            let instance = module.instance;
            let mut store = &mut module.store;

            let function = instance
                .get_typed_func::<u32, u32>(&store, module.name)
                .expect("[CRITICAL][MODULES]: failed to get a typed function");

            let result = function.call(&mut store, guest_id as u32);

            // Return the guest ID if the module did not panic; Otherwise, restore the module.
            if let Ok(guest_id) = result {
                *module_lock = Some(module);
                drop(module_lock);
                return guest_id;
            } else if let Err(cause) = result {
                *module_lock = Some(module.recover(panic_count, cause));
                panic_count += 1;
                continue;
            }
        }
    }

    pub fn claim_assigned_guest(guest_id: usize, hart_id: usize) -> u32 {
        let mut module_lock = CLAIM_ASSIGNED_GUEST_MODULE.lock();

        let mut panic_count = 0;
        // Subsequent loop iterations restore the module if it will panic.
        loop {
            let mut module: WasmModule<u32> = module_lock
                .take()
                .expect("[CRITICAL][MODULES]: failed to move module from the Mutex lock");

            let instance = &mut module.instance;
            let store = &mut module.store;

            let function = instance
                .get_typed_func::<(u32, u32), u32>(&*store, module.name)
                .expect("[CRITICAL][MODULES]: failed to get a typed function from the ");

            let result = function.call(&mut *store, (guest_id as u32, hart_id as u32));

            // Return the local guest ID if the module did not panic; Otherwise, restore the module.
            if let Ok(local_guest_id) = result {
                *module_lock = Some(module);
                drop(module_lock);
                return local_guest_id;
            } else if let Err(cause) = result {
                *module_lock = Some(module.recover(panic_count, cause));
                panic_count += 1;
                continue;
            }
       }
    }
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
            *wasm_guest_module_lock = Some(module.recover(panic_count, cause));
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
