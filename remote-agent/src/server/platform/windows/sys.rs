//! The running binary and random numbers.

use std::fs;
use std::io;

use windows::Win32::Security::Cryptography::ProcessPrng;

/// The bytes of the running binary.
pub fn read_own_binary() -> io::Result<Vec<u8>> {
    fs::read(std::env::current_exe()?)
}

/// `N` random bytes from the system, if it gives them.
pub fn random_bytes<const N: usize>() -> Option<[u8; N]> {
    let mut bytes = [0u8; N];
    // SAFETY: it fills the slice it is given.
    unsafe { ProcessPrng(&mut bytes) }.as_bool().then_some(bytes)
}

/// A random number from the system, if it gives one.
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
