use crate::{Guest, build_modules::config_dts_parser::SharedBuffer};

pub mod generate_abi_constants;
pub mod generate_constants;
pub mod generate_wasm_constants;

pub fn detect_buffer_overlaps(buffers: &[SharedBuffer], ids: &[u32]) {
    for id in 0..ids.len() {
        if (id + 1) >= ids.len() {
            break;
        }

        let region = buffers[ids[id] as usize].region;
        let next_region = buffers[ids[id + 1] as usize].region;

        if region.end_addr() >= next_region.base_addr && region.base_addr <= next_region.end_addr()
        {
            panic!(
                "[FATAL][BUILD]: allowed to the guest regions overlaps: '{region:#?}' and '{next_region:#?}'"
            );
        }
    }
}

pub fn generate_allowed_buffer_infos_string(
    shared_buffers: &[SharedBuffer],
    max_allowed_shared_buffer_count_per_guest: usize,
    allowed_to_write_shared_buffers_vec: &Vec<u32>,
    allowed_to_read_shared_buffers_vec: &Vec<u32>,
) -> String {
    validate_shared_buffer_vecs(
        shared_buffers,
        allowed_to_write_shared_buffers_vec,
        allowed_to_read_shared_buffers_vec,
    );

    let mut allowed_shared_buffer_infos = String::from("[");
    for buffer_id in allowed_to_write_shared_buffers_vec {
        let buffer_info = format!(
            "
Some(SharedBufferInfo {{
    global_id: {buffer_id},
    policy: SharedBufferPolicy::Write(&SHARED_BUFFERS[{buffer_id}].writer_guest_type),
}}),"
        );

        allowed_shared_buffer_infos.push_str(buffer_info.as_str());
    }
    for buffer_id in allowed_to_read_shared_buffers_vec {
        let buffer_info = format!(
            "
Some(SharedBufferInfo {{
    global_id: {buffer_id},
    policy: SharedBufferPolicy::Read(&SHARED_BUFFERS[{buffer_id}].reader_guest_type),
}}),"
        );

        allowed_shared_buffer_infos.push_str(buffer_info.as_str());
    }
    allowed_shared_buffer_infos.push_str(
        "None, "
            .repeat(
                max_allowed_shared_buffer_count_per_guest
                    - (allowed_to_write_shared_buffers_vec.len()
                        + allowed_to_read_shared_buffers_vec.len()),
            )
            .as_str(),
    );

    allowed_shared_buffer_infos.push(']');

    allowed_shared_buffer_infos
}

fn generate_guest_vcpus(guest: &Guest, max_supported_harts_per_guest: usize) -> String {
    let mut vcpus: String = String::from("[");
    vcpus.push_str(
        "Some(crate::arch::Vcpu::zeroed()), "
            .repeat(guest.hart_capacity)
            .as_str(),
    );
    vcpus.push_str(
        "None, "
            .repeat(max_supported_harts_per_guest - guest.hart_capacity)
            .as_str(),
    );
    vcpus.push(']');

    vcpus
}

pub fn validate_shared_buffer_vecs(
    shared_buffers: &[SharedBuffer],
    allowed_to_write_shared_buffers_vec: &Vec<u32>,
    allowed_to_read_shared_buffers_vec: &Vec<u32>,
) {
    let mut allowed_shared_buffers_vec: Vec<u32> = Vec::new();
    allowed_shared_buffers_vec.extend(allowed_to_read_shared_buffers_vec);
    allowed_shared_buffers_vec.extend(allowed_to_write_shared_buffers_vec);
    allowed_shared_buffers_vec.sort();

    // Check if allowed to the guest shared buffer regions overlaps.
    detect_buffer_overlaps(shared_buffers, &allowed_shared_buffers_vec);

    // Buffer cannot allow the same guest for both reading and writing purposes.
    let unique: std::collections::HashSet<_> = allowed_shared_buffers_vec.iter().collect();
    assert_eq!(
        unique.len(),
        allowed_shared_buffers_vec.len(),
        "[FATAL][CONFIG]: buffer cannot be allowed for guests for both reading and writing"
    );
}
