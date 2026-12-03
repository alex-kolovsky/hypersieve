use super::registers;
use crate::arch::{HYPERSIEVE_EID, VcpuInterface, riscv64::vcpu::Vcpu};
use core::arch::asm;

#[inline(always)]
pub fn handle_ecall(vcpu_ref: &mut Vcpu) {
    // Ecall
    unsafe {
        match vcpu_ref.gprs[registers::A7_OFFSET] {
            // Base extension
            0x10 => {
                let a7 = vcpu_ref.gprs[registers::A7_OFFSET];
                let a6 = vcpu_ref.gprs[registers::A6_OFFSET];
                let mut a1 = vcpu_ref.gprs[registers::A1_OFFSET];
                let mut a0 = vcpu_ref.gprs[registers::A0_OFFSET];
                asm!("ecall", inout("a0") a0, inout("a1") a1, in("a7") a7, in("a6") a6);
                vcpu_ref.gprs[registers::A1_OFFSET] = a1;
                vcpu_ref.gprs[registers::A0_OFFSET] = a0;
            }
            // Legacy putchar extension
            0x01 => {
                let a0 = vcpu_ref.gprs[registers::A0_OFFSET];

                asm!("ecall", in("a7") 0x01, in("a0") a0);
            }
            HYPERSIEVE_EID => hypercall(vcpu_ref),
            ecall_eid => panic!("[CRITICAL][TRAP]: ecall EID ({ecall_eid}) cannot be processed."),
        }

        // Advance the guest's PC by 4 bytes to step past the ecall instruction and prevent an infinite loop.
        vcpu_ref.sepc += 4;
        vcpu_ref.run();
    }
}

#[inline(always)]
fn hypercall(vcpu_ref: &mut Vcpu) {
    let function_id = vcpu_ref.gprs[registers::A6_OFFSET];

    match function_id {
        // HSV_FID_IPC_GET_INFO
        0x10 => {
            let buffer_id = vcpu_ref.gprs[registers::A0_OFFSET];
            unsafe {
                let buffer_info = (*vcpu_ref.guest).shared_buffer_infos[buffer_id as usize]
                    .as_ref()
                    .unwrap();

                let ipc_info = buffer_info.pack_ipc_info();
                vcpu_ref.gprs[registers::A0_OFFSET] = ipc_info;
            }
        }

        // HSV_FID_IPC_NOTIFY
        0x11 => {
            let buffer_id = vcpu_ref.gprs[registers::A0_OFFSET];
            let guest = unsafe { &*vcpu_ref.guest };
            let global_buffer_id = guest.shared_buffer_infos[buffer_id as usize]
                .as_ref()
                .unwrap()
                .global_id;

            let buffer = &crate::SHARED_BUFFERS[global_buffer_id];

            if buffer.reader_guest_type == crate::ipc::GuestType::Native {
                panic!(
                    "[CRITICAL][GUEST]: HSV_FID_IPC_NOTIFY was called for a standard, not wasm guest: {buffer:#?}"
                )
            }

            let reader_guest_id = buffer.reader_guest_id;
            crate::wasm::guests::run_wasm_guest(reader_guest_id);
        }
        _ => panic!("[CRITICAL][TRAP]: Hypercall function ID ({function_id}) cannot be processed."),
    }
}
