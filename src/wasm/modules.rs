use wasmi::{AsContext, Caller, Instance, Linker, Module, Store};

use crate::{
    arch::{Cpu, HardwareInterface},
    wasm::ENGINE,
};

#[derive(Debug)]
pub struct WasmModule<T>
where
    T: Clone,
{
    pub name: &'static str,
    pub instance: Instance,
    pub store: Store<T>,
    standard_store_value: T,
    linker: Linker<T>,
    pub module: Module,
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
    pub fn new(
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
        let module = Module::new(engine, wasm).expect(
            "[FATAL][MODULES]: failed to create wasmi::Module: most likely it is module fails",
        );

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

    pub fn recover(mut self, panic_count: &mut usize, cause: wasmi::Error) -> Self {
        match panic_count {
            // At the first panic of the module, simply reset its Store.
            0 => {
                crate::println!(
                    "[WARN][MODULES]:{} module '{}' panicked (1/3): {cause}",
                    self.spare_prefix(),
                    self.name
                );

                self.reset_store();
                self
            }
            // At the second - reset its Instance and Store.
            1 => {
                crate::println!(
                    "[WARN][MODULES]:{} module '{}' panicked (2/3): {cause}",
                    self.spare_prefix(),
                    self.name
                );

                self.reset_instance();
                self
            }
            // Replace the current module with the spare one on the third fault.
            2 => {
                if let Some(spare_wasm_module) = &self.spare_wasm_module {
                    *panic_count = 0;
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
            " spare"
        } else {
            ""
        }
    }
}

pub static CLAIM_GUEST_MODULE: spin::Mutex<Option<WasmModule<usize>>> = spin::Mutex::new(None);
pub static CLAIM_ASSIGNED_GUEST_MODULE: spin::Mutex<Option<WasmModule<usize>>> =
    spin::Mutex::new(None);
pub static ALLOCATOR_MODULE: spin::Mutex<Option<WasmModule<usize>>> = spin::Mutex::new(None);

pub fn init_wasm_modules() {
    let mut claim_assigned_guest = CLAIM_ASSIGNED_GUEST_MODULE.lock();
    *claim_assigned_guest = Some(WasmModule::new(
        crate::CLAIM_ASSIGNED_GUEST_MODULE_WASM.data,
        0usize,
        crate::CLAIM_ASSIGNED_GUEST_MODULE_WASM.spare_module_data,
        init_claim_assigned_guest_module,
        "claim_assigned_guest",
    ));
    drop(claim_assigned_guest);

    let mut claim_guest = CLAIM_GUEST_MODULE.lock();
    *claim_guest = Some(WasmModule::new(
        crate::CLAIM_GUEST_MODULE_WASM.data,
        0usize,
        crate::CLAIM_GUEST_MODULE_WASM.spare_module_data,
        init_claim_guest_module,
        "claim_guest",
    ));
    drop(claim_guest);

    let mut allocator = ALLOCATOR_MODULE.lock();
    *allocator = Some(WasmModule::new(
        crate::ALLOCATOR_MODULE_WASM.data,
        0usize,
        crate::ALLOCATOR_MODULE_WASM.spare_module_data,
        init_output_fn,
        "allocator",
    ));
    drop(allocator);
}

pub fn init_output_fn(linker: &mut Linker<usize>) {
    linker
        .func_wrap(
            "env",
            "print",
            |caller: Caller<'_, usize>, memory_offset: u64, size: u64| {
                // Get the entire memory of the Wasm guest slice.
                let memory: &[u8] = caller
                    .get_export("memory")
                    .expect("[CRITICAL][GUEST]: failed to export memory from the wasm guest")
                    .into_memory()
                    .expect("[CRITICAL][GUEST]: failed to transform Extern struct into Memory")
                    .data(caller.as_context());

                // Access the required data region of the Wasm guest memory.
                let data = memory
                    .get((memory_offset as usize)..(memory_offset as usize + size as usize))
                    .expect("[CRITICAL][GUEST]: failed to get the data on the wasm guest write");
                crate::print!("\n[INFO][MODULES]: print function is called: ");
                data.iter().for_each(|x| crate::print!("{}", *x as char));
                crate::print!("\n");
            },
        )
        .expect("[FATAL][MODULES]: failed to wrap a function");
}

pub fn init_claim_guest_module(linker: &mut Linker<usize>) {
    linker
        .func_wrap(
            "env",
            "claim_vcpu_for_hart_if_available",
            |_caller: Caller<'_, usize>, guest_id: u32| -> u32 {
                crate::guest::claim_vcpu_for_hart_if_available(guest_id as usize) as u32
            },
        )
        .expect("[FATAL][MODULES]: failed to wrap a function");
    init_output_fn(linker);
}

fn init_claim_assigned_guest_module(linker: &mut Linker<usize>) {
    linker
        .func_wrap(
            "env",
            "claim_assigned_hart_slot_if_available",
            |_caller: Caller<'_, usize>, guest_id: u32| -> u32 {
                crate::guest::claim_assigned_hart_slot_if_available(guest_id as usize) as u32
            },
        )
        .expect("[FATAL][MODULES]: failed to wrap a function");
    init_output_fn(linker);
}

pub struct Modules;

impl Modules {
    pub fn claim_guest(guest_id: usize) -> u32 {
        run_module::<u32>(
            &CLAIM_GUEST_MODULE,
            |instance: Instance, store: &mut Store<usize>| {
                let function = instance
                    .get_typed_func::<u32, u32>(&store, "claim_guest")
                    .expect("[CRITICAL][MODULES]: failed to get a typed function");

                function.call(store, guest_id as u32)
            },
        )
    }

    pub fn claim_assigned_guest(guest_id: usize, hart_id: usize) -> u32 {
        run_module::<u32>(
            &CLAIM_ASSIGNED_GUEST_MODULE,
            |instance: Instance, store: &mut Store<usize>| {
                let function = instance
                    .get_typed_func::<(u32, u32), u32>(&store, "claim_assigned_guest")
                    .expect("[CRITICAL][MODULES]: failed to get a typed function");

                function.call(store, (guest_id as u32, hart_id as u32))
            },
        )

        //
    }
}

pub struct Allocator;
impl Allocator {
    pub fn alloc_init(heap_size: u64) {
        let result = run_module::<i32>(
            &ALLOCATOR_MODULE,
            |instance: Instance, store: &mut Store<usize>| {
                let function = instance
                    .get_typed_func::<u64, i32>(&store, "init")
                    .expect("[CRITICAL][MODULES]: failed to get a typed function");

                function.call(store, heap_size)
            },
        );

        if result != 0 {
            panic!("[FATAL][ALLOCATOR]: failed to initialize allocator: error code {result}");
        }
    }
    pub fn alloc(size: u64, align: u64) -> u64 {
        run_module::<u64>(
            &ALLOCATOR_MODULE,
            |instance: Instance, store: &mut Store<usize>| {
                let function = instance
                    .get_typed_func::<(u64, u64), u64>(&store, "alloc")
                    .expect("[CRITICAL][MODULES]: failed to get a typed function");

                function.call(store, (size, align))
            },
        )
    }

    pub fn dealloc(ptr: u64, size: u64, align: u64) {
        run_module::<()>(
            &ALLOCATOR_MODULE,
            |instance: Instance, store: &mut Store<usize>| {
                let function = instance
                    .get_typed_func::<(u64, u64, u64), ()>(&store, "dealloc")
                    .expect("[CRITICAL][MODULES]: failed to get a typed function");

                function.call(store, (ptr, size, align))
            },
        );
    }

    pub fn realloc(ptr: u64, size: u64, align: u64, new_size: u64) -> u64 {
        run_module::<u64>(
            &ALLOCATOR_MODULE,
            |instance: Instance, store: &mut Store<usize>| {
                let function = instance
                    .get_typed_func::<(u64, u64, u64, u64), u64>(&store, "realloc")
                    .expect("[CRITICAL][MODULES]: failed to get a typed function");

                function.call(store, (ptr, size, align, new_size))
            },
        )
    }
}

pub fn run_module<T>(
    module_mutex: &spin::Mutex<Option<WasmModule<usize>>>,
    call_function: impl Fn(Instance, &mut Store<usize>) -> Result<T, wasmi::Error>,
) -> T {
    let hart_id = Cpu::read_hart_id();
    let hart = &crate::HARTS[hart_id];

    // Use the Wasm runtime's allocator during runtime execution.
    hart.switch_to_wasm_runtime_alloc();
    let mut panic_count = 0;
    let mut module_lock = module_mutex.lock();
    // Subsequent loop iterations restore the module if it will panic.
    loop {
        let mut module: WasmModule<usize> = module_lock
            .take()
            .expect("[CRITICAL][MODULES]: failed to move module from the Mutex lock");
        let instance = module.instance;
        let store = &mut module.store;

        let output_res = call_function(instance, store);

        // Return the guest ID if the module did not panic; Otherwise, restore the module.
        if let Ok(output) = output_res {
            *module_lock = Some(module);
            drop(module_lock);

            // Switch back to the hypervisor's allocator at the end of runtime execution.
            hart.switch_to_hypervisor_alloc();
            return output;
        } else if let Err(cause) = output_res {
            *module_lock = Some(module.recover(&mut panic_count, cause));
            panic_count += 1;
            continue;
        }
    }
}
