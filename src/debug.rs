#[macro_export]
macro_rules! fatal {
    ($($arg:tt)*) => {
        use $crate::arch::HardwareInterface;
        let level = 1;

        if level <= hypersieve_abi::LOG_LEVEL {
            panic!("[FATAL]{}", format_args!($($arg)*));
        }

        loop {
            $crate::arch::Cpu::wait_for_interrupt();
        }
    };
}

#[macro_export]
macro_rules! critical {
    ($($arg:tt)*) => {
        use $crate::arch::HardwareInterface;
        let level = 1;

        if level <= hypersieve_abi::LOG_LEVEL {
            panic!("[CRITICAL]{}", format_args!($($arg)*));
        }

        loop {
            $crate::arch::Cpu::wait_for_interrupt();
        }
    };
}

#[macro_export]
macro_rules! error {
    ($($arg:tt)*) => {
        let level = 2;

        if level <= hypersieve_abi::LOG_LEVEL {
            $crate::println!("[ERROR]{}", format_args!($($arg)*));
        }
    };
}

#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => {
        let level = 3;

        if level <= hypersieve_abi::LOG_LEVEL {
            $crate::println!("[WARN]{}", format_args!($($arg)*));
        }
    };
}

#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => {
        let level = 4;

        if level <= hypersieve_abi::LOG_LEVEL {
            $crate::println!("[INFO]{}", format_args!($($arg)*));
        }
    };
}

#[macro_export]
macro_rules! debug {
    ($($arg:tt)*) => {
        let level = 5;

        if level <= hypersieve_abi::LOG_LEVEL {
            $crate::println!("[DEBUG]{}", format_args!($($arg)*));
        }
    };
}

#[macro_export]
macro_rules! trace {
    ($($arg:tt)*) => {
        let level = 6;

        if level <= hypersieve_abi::LOG_LEVEL {
            $crate::println!("[TRACE]{}", format_args!($($arg)*));
        }
    };
}
