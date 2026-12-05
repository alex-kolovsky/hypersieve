.section .text
.global guest_boot

# Load the legacy putchar extension ID
# into the ecall extension register (a7).
li a7, 0x01

# If the Hart ID is non-zero, this is a secondary Hart.
bnez a0, second_hart

first_hart:

    # Configure vector registers to a 32-bit width per register.
    li t0, 1
    vsetvli t1, t0, e32, m1, ta, ma

    first_hart_loop:

    # Load the ASCII character 'V' into the v31 register.
    li t0, 0x10000000
    li t1, 'V'
    vmv.v.x v31, t1

    # Print the 'V' letter from the v31 register via Uart.
    vse8.v v31, (t0)

    # It tests the save-and-restore logic of the vector extension.
    ecall

    li t0, 0x4000
    li t1, 'Z'
    sw t1, 0(t0)

    ecall

    j first_hart_loop

second_hart:

    # Write the ASCII character 'U' into the UART.
    li a0, 'U'
    li a1, 0x10000000
    amoswap.w zero, a0, (a1)
    li a1, 0xFFFFFFFFDEADBEEF
    sw a0, 0(a1)

    li t0, 0x9000
    lb a0, 0(t0)
    ecall

    j second_hart
