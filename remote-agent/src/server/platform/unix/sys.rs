//! The running binary and random numbers.

use std::fs;
use std::io;

/// The bytes of the running binary, from `/proc/self/exe`, which still
/// names it after an install replaces the file.
pub fn read_own_binary() -> io::Result<Vec<u8>> {
    fs::read("/proc/self/exe")
}

/// `N` random bytes from the kernel, if it gives them.
pub fn random_bytes<const N: usize>() -> Option<[u8; N]> {
    let mut bytes = [0u8; N];
    let read = unsafe { libc::getrandom(bytes.as_mut_ptr().cast(), bytes.len(), 0) };
    (read == bytes.len() as isize).then_some(bytes)
}

/// A random number from the kernel, if it gives one.
pub fn random_u64() -> Option<u64> {
    random_bytes().map(u64::from_ne_bytes)
}

/// This machine's name, if it has one that is text.
pub fn host_name() -> Option<String> {
    let mut name = [0u8; 256];
    // SAFETY: it writes at most the length it is given into `name`.
    if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0 {
        return None;
    }
    let end = name.iter().position(|byte| *byte == 0).unwrap_or(name.len());
    std::str::from_utf8(&name[..end]).ok().filter(|name| !name.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_has_the_name_the_kernel_says() {
        let kernels = fs::read_to_string("/proc/sys/kernel/hostname").unwrap();
        assert_eq!(host_name().as_deref(), Some(kernels.trim()));
    }

    #[test]
    fn random_bytes_differ_each_time() {
        let bytes = random_bytes::<16>().unwrap();
        assert_ne!(bytes, random_bytes::<16>().unwrap());
        assert_ne!(bytes, [0; 16]);
        assert_ne!(random_u64(), random_u64());
    }
}
