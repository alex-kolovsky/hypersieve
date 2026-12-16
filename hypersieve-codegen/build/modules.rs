use std::io::Write;

use wasmtime::Engine;

#[derive(serde::Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
pub struct ModuleInfo {
    path: String,
    spare_module_path: Option<String>,
}
#[derive(serde::Deserialize, Debug)]
pub struct ModulesConfig {
    // The mappings field represents a module's name along with its path.
    pub mappings: std::collections::HashMap<String, ModuleInfo>,
}

pub fn parse() -> ModulesConfig {
    // Parse the toml file directly into the ModulesConfig struct.
    let toml_content = std::fs::read_to_string(crate::MODULES_TOML_PATH)
        .expect("[FATAL][BUILD]: failed to read the modules description file");

    let config: ModulesConfig =
        toml::from_str(&toml_content).expect("[FATAL][BUILD]: failed to parse Toml file");
    config
}

pub fn generate_module_paths(target_arch: &crate::TargetArch, out_dir: &str, engine: &Engine) {
    let module_mappings_file_path = std::path::Path::new(out_dir).join("module_mappings.rs");

    let mut module_mappings_file = std::fs::File::create(module_mappings_file_path)
        .expect("[FATAL][BUILD]: failed to create a file");

    let module_config = parse();

    // Ensure that all required modules are declared in the file.
    for req in target_arch.get_required_modules() {
        assert!(
            module_config.mappings.contains_key(&req),
            "[FATAL][CONFIG]: missing nodule declaration: {}",
            req
        );
    }

    // Generate static variables containing module data.
    for (module_name, module_info) in module_config.mappings {
        let absolute_path = format!("{}{}", crate::root_dir!(), module_info.path.as_str());

        let wasm_module_data = std::fs::read(std::path::Path::new(&absolute_path))
            .expect("[FATAL][BUILD]: failed to read wasm module data");
        let cwasm_module_data = engine
            .precompile_module(&wasm_module_data)
            .expect("[FATAL][BUILD]: failed to precompile wasm file");

        let cwasm_spare_module_data_str = if let Some(relative_path) = module_info.spare_module_path
        {
            let spare_module_absolute_path =
                format!("{}{}", crate::root_dir!(), relative_path.as_str(),);
            let wasm_spare_module_data =
                std::fs::read(std::path::Path::new(&spare_module_absolute_path))
                    .expect("[FATAL][BUILD]: failed to read wasm module data");
            format!(
                "Some({:#?})",
                engine
                    .precompile_module(&wasm_spare_module_data)
                    .expect("[FATAL][BUILD]: failed to precompile spare wasm file")
            )
        } else {
            String::from("None")
        };

        let str = format!(
            "pub static {}_MODULE_WASM: crate::wasm::modules::WasmModuleInfo = crate::wasm::modules::WasmModuleInfo {{
                name: \"{module_name}\",
                data: &{cwasm_module_data:#?},
                spare_module_data: {cwasm_spare_module_data_str},
            }};",
            module_name.to_uppercase()
        );

        writeln!(module_mappings_file, "{str}")
            .expect("[FATAL][BUILD]: failed to perform a write to the file");
    }
}
