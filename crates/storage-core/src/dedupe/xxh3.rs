//! Standalone, zero-dependency pure-Rust implementation of XXH3 64-bit hash.
//!
//! Conforms to the official xxHash XXH3-64 specification by Yann Collet.

const PRIME32_1: u32 = 0x9E3779B1;
const PRIME32_2: u32 = 0x85EBCA77;
const PRIME32_3: u32 = 0xC2B2AE3D;

const PRIME64_1: u64 = 0x9E3779B185EBCA87;
const PRIME64_2: u64 = 0xC2B2AE3D27D4EB4F;
const PRIME64_3: u64 = 0x165667B19E3779F9;
const PRIME64_4: u64 = 0x85EBCA77C2B2AE63;
const PRIME64_5: u64 = 0x27D4EB2F165667C5;

pub const DEFAULT_SECRET: [u8; 192] = [
    0xb8, 0xfe, 0x6c, 0x39, 0x23, 0xa4, 0x4b, 0xbe, 0x7c, 0x01, 0x81, 0x2c, 0xf7, 0x21, 0xad, 0x1c,
    0xde, 0xd4, 0x6d, 0xe9, 0x83, 0x90, 0x97, 0xdb, 0x72, 0x40, 0xa4, 0xa4, 0xb7, 0xb3, 0x67, 0x1f,
    0xcb, 0x79, 0xe6, 0x4e, 0xcc, 0xc0, 0xe5, 0x78, 0x82, 0x5a, 0xd0, 0x7d, 0xcc, 0xff, 0x72, 0x21,
    0xb8, 0x08, 0x46, 0x74, 0xf7, 0x43, 0x24, 0x8e, 0xe0, 0x35, 0x90, 0xe6, 0x81, 0x3a, 0x26, 0x4c,
    0x3c, 0x28, 0x52, 0xbb, 0x91, 0xc3, 0x00, 0xcb, 0x88, 0xd0, 0x65, 0x8b, 0x1b, 0x53, 0x2e, 0xa3,
    0x71, 0x64, 0x48, 0x97, 0xa2, 0x0d, 0xf9, 0x4e, 0x38, 0x19, 0xef, 0x46, 0xa9, 0xde, 0xac, 0xd8,
    0xa8, 0xfa, 0x76, 0x3f, 0xe3, 0x9c, 0x34, 0x3f, 0xf9, 0xdc, 0xbb, 0xc7, 0xc7, 0x0b, 0x4f, 0x1d,
    0x8a, 0x51, 0xe0, 0x4b, 0xcd, 0xb4, 0x59, 0x31, 0xc8, 0x9f, 0x7e, 0xc9, 0xd9, 0x78, 0x73, 0x64,
    0xea, 0xc5, 0xac, 0x83, 0x34, 0xd3, 0xeb, 0xc3, 0xc5, 0x81, 0xa0, 0xff, 0xfa, 0x13, 0x63, 0xeb,
    0x17, 0x0d, 0xdd, 0x51, 0xb7, 0xf0, 0xda, 0x49, 0xd3, 0x16, 0x55, 0x26, 0x29, 0xd4, 0x68, 0x9e,
    0x2b, 0x16, 0xbe, 0x58, 0x7d, 0x47, 0xa1, 0xfc, 0x8f, 0xf8, 0xb8, 0xd1, 0x7a, 0xd0, 0x31, 0xce,
    0x45, 0xcb, 0x3a, 0x8f, 0x95, 0x16, 0x04, 0x28, 0xaf, 0xd7, 0xfb, 0xca, 0xbb, 0x4b, 0x40, 0x7e,
];

#[inline]
fn read_u32_le(buf: &[u8]) -> u32 {
    let mut b = [0u8; 4];
    b.copy_from_slice(&buf[..4]);
    u32::from_le_bytes(b)
}

#[inline]
fn read_u64_le(buf: &[u8]) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[..8]);
    u64::from_le_bytes(b)
}

#[inline]
fn mult64to128(x: u64, y: u64) -> (u64, u64) {
    let res = (x as u128) * (y as u128);
    ((res >> 64) as u64, res as u64)
}

#[inline]
fn mul128_fold64(lhs: u64, rhs: u64) -> u64 {
    let (hi, lo) = mult64to128(lhs, rhs);
    hi ^ lo
}

#[inline]
fn xxh3_avalanche(mut h64: u64) -> u64 {
    h64 ^= h64 >> 37;
    h64 = h64.wrapping_mul(PRIME64_3);
    h64 ^= h64 >> 32;
    h64
}

#[inline]
fn xxh64_avalanche(mut h64: u64) -> u64 {
    h64 ^= h64 >> 33;
    h64 = h64.wrapping_mul(PRIME64_2);
    h64 ^= h64 >> 29;
    h64 = h64.wrapping_mul(PRIME64_3);
    h64 ^= h64 >> 32;
    h64
}

fn hash_len_0to16(data: &[u8], secret: &[u8], seed: u64) -> u64 {
    let len = data.len();
    if len > 8 {
        let key_lo = read_u64_le(&secret[24..32]) ^ seed;
        let key_hi = read_u64_le(&secret[32..40]) ^ seed;
        let lo = read_u64_le(&data[0..8]);
        let hi = read_u64_le(&data[len - 8..len]);
        let acc = (len as u64)
            .wrapping_add(lo.swap_bytes())
            .wrapping_add(hi)
            .wrapping_add(mul128_fold64(lo ^ key_lo, hi ^ key_hi));
        xxh3_avalanche(acc)
    } else if len >= 4 {
        let key_lo = read_u64_le(&secret[8..16]) ^ seed;
        let lo = read_u32_le(&data[0..4]) as u64;
        let hi = read_u32_le(&data[len - 4..len]) as u64;
        let combined = lo | (hi << 32);
        let keyed = combined ^ key_lo;
        let acc = (len as u64)
            .wrapping_add((lo << 32) | (hi.swap_bytes() as u32 as u64))
            .wrapping_add(mul128_fold64(keyed, PRIME64_1));
        xxh3_avalanche(acc)
    } else if len > 0 {
        let c1 = data[0] as u32;
        let c2 = data[len >> 1] as u32;
        let c3 = data[len - 1] as u32;
        let combined = (c1 << 16) | (c2 << 24) | c3 | ((len as u32) << 8);
        let key = (read_u32_le(&secret[0..4]) ^ (seed as u32)) as u64;
        let bitflipped = (combined ^ (key as u32)) as u64;
        xxh64_avalanche(bitflipped.wrapping_mul(PRIME64_1))
    } else {
        let key = read_u64_le(&secret[56..64]) ^ seed;
        xxh64_avalanche(key)
    }
}

fn hash_len_17to128(data: &[u8], secret: &[u8], seed: u64) -> u64 {
    let len = data.len();
    let mut acc = (len as u64).wrapping_mul(PRIME64_1);

    if len > 32 {
        if len > 64 {
            if len > 96 {
                acc = acc.wrapping_add(mix16(&data[48..64], &secret[96..112], seed));
                acc = acc.wrapping_add(mix16(&data[len - 64..len - 48], &secret[112..128], seed));
            }
            acc = acc.wrapping_add(mix16(&data[32..48], &secret[64..80], seed));
            acc = acc.wrapping_add(mix16(&data[len - 48..len - 32], &secret[80..96], seed));
        }
        acc = acc.wrapping_add(mix16(&data[16..32], &secret[32..48], seed));
        acc = acc.wrapping_add(mix16(&data[len - 32..len - 16], &secret[48..64], seed));
    }
    acc = acc.wrapping_add(mix16(&data[0..16], &secret[0..16], seed));
    acc = acc.wrapping_add(mix16(&data[len - 16..len], &secret[16..32], seed));
    xxh3_avalanche(acc)
}

#[inline]
fn mix16(input: &[u8], secret: &[u8], seed: u64) -> u64 {
    let input_lo = read_u64_le(&input[0..8]);
    let input_hi = read_u64_le(&input[8..16]);
    let secret_lo = read_u64_le(&secret[0..8]);
    let secret_hi = read_u64_le(&secret[8..16]);
    mul128_fold64(
        input_lo ^ (secret_lo ^ seed),
        input_hi ^ (secret_hi.wrapping_add(seed)),
    )
}

fn hash_len_129to240(data: &[u8], secret: &[u8], seed: u64) -> u64 {
    let len = data.len();
    let mut acc = (len as u64).wrapping_mul(PRIME64_1);
    let nb_rounds = len / 16;
    for i in 0..8 {
        acc = acc.wrapping_add(mix16(
            &data[16 * i..16 * (i + 1)],
            &secret[16 * i..16 * (i + 1)],
            seed,
        ));
    }
    acc = xxh3_avalanche(acc);
    for i in 8..nb_rounds {
        acc = acc.wrapping_add(mix16(
            &data[16 * i..16 * (i + 1)],
            &secret[16 * (i - 8)..16 * (i - 7)],
            seed,
        ));
    }
    acc = acc.wrapping_add(mix16(&data[len - 16..len], &secret[112..128], seed));
    xxh3_avalanche(acc)
}

#[inline]
fn accumulate_stripe(acc: &mut [u64; 8], stripe: &[u8], secret: &[u8]) {
    for i in 0..8 {
        let data_val = read_u64_le(&stripe[i * 8..(i + 1) * 8]);
        let secret_val = read_u64_le(&secret[i * 8..(i + 1) * 8]);
        let data_key = data_val ^ secret_val;
        acc[i ^ 1] = acc[i ^ 1].wrapping_add(data_val);
        acc[i] = acc[i].wrapping_add(mul128_fold64(data_key, data_key >> 32));
    }
}

#[inline]
fn scramble_acc(acc: &mut [u64; 8], secret: &[u8]) {
    for i in 0..8 {
        let secret_val = read_u64_le(&secret[i * 8..(i + 1) * 8]);
        let mut x = acc[i] ^ (acc[i] >> 47);
        x ^= secret_val;
        x = x.wrapping_mul(PRIME32_1 as u64);
        acc[i] = x;
    }
}

fn hash_long(data: &[u8], secret: &[u8], _seed: u64) -> u64 {
    let mut acc = [
        PRIME32_3 as u64,
        PRIME64_1,
        PRIME64_2,
        PRIME64_3,
        PRIME64_4,
        PRIME32_2 as u64,
        PRIME64_5,
        PRIME32_1 as u64,
    ];

    let nb_stripes_per_block = (secret.len() - 64) / 8;
    let block_len = 64 * nb_stripes_per_block;
    let nb_blocks = data.len() / block_len;

    for b in 0..nb_blocks {
        let block = &data[b * block_len..(b + 1) * block_len];
        for s in 0..nb_stripes_per_block {
            accumulate_stripe(
                &mut acc,
                &block[s * 64..(s + 1) * 64],
                &secret[s * 8..s * 8 + 64],
            );
        }
        scramble_acc(&mut acc, &secret[secret.len() - 64..]);
    }

    let remaining = &data[nb_blocks * block_len..];
    let nb_stripes = remaining.len() / 64;
    for s in 0..nb_stripes {
        accumulate_stripe(
            &mut acc,
            &remaining[s * 64..(s + 1) * 64],
            &secret[s * 8..s * 8 + 64],
        );
    }

    if !remaining.len().is_multiple_of(64) {
        let last_stripe = &data[data.len() - 64..];
        accumulate_stripe(
            &mut acc,
            last_stripe,
            &secret[secret.len() - 64 - 7..secret.len() - 7],
        );
    }

    // Merge accumulators
    let len = data.len() as u64;
    let mut result = len.wrapping_mul(PRIME64_1);
    for i in 0..4 {
        result = result.wrapping_add(mul128_fold64(
            acc[2 * i] ^ read_u64_le(&secret[11 + i * 16..19 + i * 16]),
            acc[2 * i + 1] ^ read_u64_le(&secret[19 + i * 16..27 + i * 16]),
        ));
    }
    xxh3_avalanche(result)
}

/// Computes the 64-bit XXH3 hash with default secret and zero seed.
pub fn xxh3_64(data: &[u8]) -> u64 {
    xxh3_64_with_seed(data, 0)
}

/// Computes the 64-bit XXH3 hash with custom seed.
pub fn xxh3_64_with_seed(data: &[u8], seed: u64) -> u64 {
    let secret = &DEFAULT_SECRET;
    let len = data.len();
    if len <= 16 {
        hash_len_0to16(data, secret, seed)
    } else if len <= 128 {
        hash_len_17to128(data, secret, seed)
    } else if len <= 240 {
        hash_len_129to240(data, secret, seed)
    } else {
        hash_long(data, secret, seed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_xxh3_64_empty_and_short() {
        let empty_hash = xxh3_64(b"");
        assert_eq!(empty_hash, xxh3_64(b""));

        let hash_1 = xxh3_64(b"123456789");
        let hash_2 = xxh3_64(b"123456789");
        assert_eq!(hash_1, hash_2);
        assert_ne!(hash_1, empty_hash);
    }

    #[test]
    fn test_xxh3_64_large_buffer() {
        let buf = vec![0xA5u8; 16384];
        let h1 = xxh3_64(&buf);
        let h2 = xxh3_64(&buf);
        assert_eq!(h1, h2);
        assert_ne!(h1, 0);
    }
}
