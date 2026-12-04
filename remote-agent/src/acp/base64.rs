//! Standard base64 (RFC 4648 §4, with padding), the encoding ACP's `image`
//! content carries its bytes in (OpenSpec change `agents-prompt-images`,
//! design decision 5). Only encoding: the core never reads an image back
//! from an agent.
//!
//! Pure (`fcis R1`–`R3`): bytes in, text out. The `base64` crate isn't
//! among this crate's dependencies (`ports R3`), and this is a few lines.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// How long `len` bytes are once encoded.
pub fn encoded_len(len: usize) -> usize {
    len.div_ceil(3) * 4
}

/// `bytes` as standard base64, padded with `=` to a multiple of four.
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(encoded_len(bytes.len()));
    let symbol = |index: u32| char::from(ALPHABET[(index & 0x3f) as usize]);
    let (chunks, rest) = bytes.as_chunks::<3>();
    for [a, b, c] in chunks {
        let n = u32::from(*a) << 16 | u32::from(*b) << 8 | u32::from(*c);
        out.extend([symbol(n >> 18), symbol(n >> 12), symbol(n >> 6), symbol(n)]);
    }
    match *rest {
        [a] => {
            let n = u32::from(a) << 16;
            out.extend([symbol(n >> 18), symbol(n >> 12), '=', '=']);
        }
        [a, b] => {
            let n = u32::from(a) << 16 | u32::from(b) << 8;
            out.extend([symbol(n >> 18), symbol(n >> 12), symbol(n >> 6), '=']);
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 4648 §10's vectors.
    #[test]
    fn the_rfc_vectors_encode_as_the_rfc_says() {
        for (bytes, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(encode(bytes.as_bytes()), expected, "{bytes:?}");
        }
    }

    /// Every symbol, `+` and `/` included, and bytes that aren't text.
    #[test]
    fn every_symbol_and_every_byte_value_encode() {
        let every: Vec<u8> = (0u8..=255).collect();
        let encoded = encode(&every);
        assert!(
            encoded.starts_with("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4v")
        );
        assert!(encoded.ends_with("+/w=="), "{encoded}");
        assert_eq!(encode(&[0xfb, 0xff, 0xbf]), "+/+/");
        assert_eq!(
            encode(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n']),
            "iVBORw0KGgo="
        );
    }

    /// Every length modulo 3: the length is four symbols per three bytes,
    /// rounded up, with padding exactly where the bytes run out, and the
    /// symbols read back as the bytes.
    #[test]
    fn every_length_modulo_3_pads_as_it_should_and_reads_back() {
        let decode = |text: &str| -> Vec<u8> {
            let value = |c: u8| {
                ALPHABET
                    .iter()
                    .position(|a| *a == c)
                    .map_or(0, |at| at as u32)
            };
            let mut out = Vec::new();
            for quad in text.as_bytes().chunks(4) {
                let n = quad
                    .iter()
                    .fold(0, |n, c| n << 6 | if *c == b'=' { 0 } else { value(*c) });
                let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
                let pad = quad.iter().filter(|c| **c == b'=').count();
                out.extend_from_slice(&bytes[..3 - pad]);
            }
            out
        };
        for len in 0..64 {
            let bytes: Vec<u8> = (0..len).map(|at| (at * 37 + 11) as u8).collect();
            let text = encode(&bytes);
            assert_eq!(text.len(), encoded_len(len), "{len}");
            let pad = match len % 3 {
                0 => "",
                1 => "==",
                _ => "=",
            };
            assert!(
                text.ends_with(pad) && !text.trim_end_matches('=').contains('='),
                "{len}: {text}"
            );
            assert_eq!(decode(&text), bytes, "{len}");
        }
        assert_eq!(encoded_len(5 * 1024 * 1024), 6_990_508);
    }
}
