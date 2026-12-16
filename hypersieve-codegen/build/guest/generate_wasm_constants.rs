use crate::build_modules::{
    config_dts_parser::HypervisorConfiguration, guest::generate_allowed_buffer_infos_string,
};
use std::io::Write;

pub fn generate_wasm_guest_constants(
    out_dir: &str,
    hypervisor_configuration: &HypervisorConfiguration,
) {
    let wasm_guest_constants_file_path =
        std::path::Path::new(out_dir).join("wasm_guest_constants.rs");
    let mut wasm_guest_constants_file = std::fs::File::create(wasm_guest_constants_file_path)
        .expect("[FATAL][BUILD]: failed to create a file");

    writeln!(
        wasm_guest_constants_file,
        "
pub const MAX_LOCAL_BUFFER_COUNT: usize = {};
pub static WASM_GUESTS: [crate::wasm::guests::WasmGuest; {}] = [
        ",
        hypervisor_configuration.max_local_buffer_count,
        hypervisor_configuration.wasm_guests.len(),
    )
    .expect("[FATAL][BUILD]: failed to perform a write to the file");

    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .expect("[FATAL][BUILD]: failed to determine the cargo manifest dir from the environment");

    for wasm_guest in &hypervisor_configuration.wasm_guests {
        let temp_vec: Vec<u32> = vec![];
        let allowed_to_read_shared_buffers_vec = wasm_guest
            .allowed_to_read_shared_buffers
            .as_ref()
            .unwrap_or(&temp_vec);
        let allowed_to_write_shared_buffers_vec = wasm_guest
            .allowed_to_write_shared_buffers
            .as_ref()
            .unwrap_or(&temp_vec);

        let allowed_buffer_infos = generate_allowed_buffer_infos_string(
            &hypervisor_configuration.shared_buffers,
            hypervisor_configuration.max_allowed_shared_buffer_count_per_guest,
            allowed_to_write_shared_buffers_vec,
            allowed_to_read_shared_buffers_vec,
        );

        writeln!(
            wasm_guest_constants_file,
            "
crate::wasm::guests::WasmGuest {{
    shared_buffer_infos: {allowed_buffer_infos},
    module: spin::Mutex::new(None),
    info: crate::wasm::modules::WasmModuleInfo {{
        name: \"{}\",
        data: include_bytes!(\"{manifest_dir}/{}\"),
        spare_module_data: {},
    }},
    local_buffer_sizes: {:#?},
    local_buffers: spin::Once::new(),
}},
            ",
            wasm_guest.entry_function_name,
            wasm_guest.path,
            wasm_guest.spare_guest_path,
            wasm_guest.local_buffer_sizes,
        )
        .expect("[FATAL][BUILD]: failed to perform a write to the file");
    }

    writeln!(wasm_guest_constants_file, "];")
        .expect("[FATAL][BUILD]: failed to perform a write to the file");
}
