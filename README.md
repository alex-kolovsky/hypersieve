# Hypersieve

A bare-metal type-1 microhypervisor with WebAssembly modules, written from scratch in Rust.

## Getting Started

### Compiling Test Guest Files

To compile guest assembly test files,
you'll need the [clang](https://clang.org/) compiler infrastructure and [llvm-objcopy](https://llvm.org/docs/CommandGuide/llvm-objcopy.html) installed on your host machine.

Execute this command inside the root directory of the project to build them:

```sh
./build_guests.sh
```

### Building Wasm Modules

Ensure you have [Cargo](https://doc.rust-lang.org/cargo/getting-started/installation.html) installed, then run the build script inside the `modules` directory:

```sh
cd modules
./build_modules.sh
```

### Running the Hypervisor

After compiling guest binaries and Wasm modules, you need to compile and execute the core hypervisor.

Run this to automatically compile and run the hypervisor:

```sh
cargo run --release
```

## Modifying Configurations

Currently, the hypervisor includes these configuration files:

* `config.dts` — Contains a description of the guests and the system.
* `hardware.dts` — Describes the memory-mapped I/O (MMIO) devices.
* `modules.toml` — Binds module names to their paths.
* `drivers.toml` — Binds drivers to those MMIO devices, if required.

In addition, the hypervisor includes several test files:

* `src/arch/riscv64/guests/guest-1.S` & `src/arch/riscv64/guests/guest-2.S` — Contain guest system code written in assembly language.
* 'modules/wasm-vm-1/src/lib.rs' — Contain Wasm guest code written in WebAssembly.
* `modules/claim_guest` & `modules/claim_assigned_guest` — Modules that find next guest ID on the guest switch.
* `src/arch/riscv64/mmio/print_letter_m.rs` — Contains a function for emulating an MMIO pseudo-device.

All of these test scenarios are pre-configured in the aforementioned configuration files.
Detailed instructions and rules for making custom modifications
are specified directly within the configuration files themselves.

To learn more about modifying configuration files, please visit the [official documentation](https://kolovsky.me/hypersieve).

## License

This project is licensed under either of

- [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0)
- [MIT License](https://opensource.org/license/MIT)

at your option.


<sub>Copyright (c) 2026 Alex Kolovsky. All rights reserved.</sub>
