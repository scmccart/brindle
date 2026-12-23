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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_bytes_differ_each_time() {
        let bytes = random_bytes::<16>().unwrap();
        assert_ne!(bytes, random_bytes::<16>().unwrap());
        assert_ne!(bytes, [0; 16]);
        assert_ne!(random_u64(), random_u64());
    }
}
