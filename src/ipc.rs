use crate::guest::MemoryRegion;

#[derive(Debug)]
pub struct SharedBuffer {
    pub writer_guest_id: usize,
    pub reader_guest_id: usize,
    pub region: MemoryRegion,
    pub writer_guest_type: GuestType,
    pub reader_guest_type: GuestType,
    pub ptr: spin::Once<core::ptr::NonNull<u8>>,
}

// SAFETY: Manual `Sync` and `Send` implementations are
// required because of the `ptr` field.
// This is safe because only one guest can write to
// the buffer, which guarantees the absence of data races.
unsafe impl Sync for SharedBuffer {}
unsafe impl Send for SharedBuffer {}

#[repr(C)]
#[derive(Debug, PartialEq, Copy, Clone)]
pub enum SharedBufferPolicy {
    Write(&'static GuestType),
    Read(&'static GuestType),
}

impl SharedBufferPolicy {
    fn policy_bit(&self) -> usize {
        match self {
            SharedBufferPolicy::Read(_) => 0,
            SharedBufferPolicy::Write(_) => 1,
        }
    }
}

#[derive(Debug, PartialEq, Copy, Clone)]
pub enum GuestType {
    Native = 0,
    Wasm = 1,
}

#[derive(Debug)]
pub struct SharedBufferInfo {
    pub global_id: usize,
    pub policy: SharedBufferPolicy,
}

impl SharedBufferInfo {
    // Bits 0..=1  - memory policy.
    // Bits 2..=4  - notify type.
    // Bits 63..=5 - reserved.
    pub fn pack_ipc_info(&self) -> u64 {
        let mut notify_policy_bit = if let SharedBufferPolicy::Read(notify_policy) = self.policy {
            *notify_policy as u64
        } else {
            0
        };
        notify_policy_bit <<= 2;

        (self.policy.policy_bit() as u64) | notify_policy_bit
    }
}
