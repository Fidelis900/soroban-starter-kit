#![no_main]

use libfuzzer_sys::fuzz_target;
use soroban_sdk::{
    symbol_short, testutils::Address as _, vec, Address, Bytes, Env, IntoVal, Symbol, Val, Vec,
};

/// Maximum number of deterministic key pairs to generate and compare.
const MAX_PAIRS: u32 = 1_000_000;

/// Build a composite storage key from a prefix and a variable-length byte segment.
///
/// The encoding must be unambiguous: distinct (prefix, segment) pairs must never
/// serialize to the same byte sequence, and no serialized key may be a byte
/// prefix of another.
fn build_bytes_key(env: &Env, prefix: &[u8], segment: &[u8]) -> Val {
    let prefix_bytes = Bytes::from_slice(env, prefix);
    let segment_bytes = Bytes::from_slice(env, segment);
    (prefix_bytes, segment_bytes).into_val(env)
}

/// Build a composite storage key from a prefix and a variable-length string segment.
fn build_string_key(env: &Env, prefix: &[u8], segment: &[u8]) -> Val {
    let prefix_bytes = Bytes::from_slice(env, prefix);
    let segment_bytes = Bytes::from_slice(env, segment);
    (prefix_bytes, segment_bytes).into_val(env)
}

/// Build a nested tuple/enum style key: (prefix, (segment, tag)).
fn build_nested_key(env: &Env, prefix: &[u8], segment: &[u8], tag: u32) -> Val {
    let prefix_bytes = Bytes::from_slice(env, prefix);
    let segment_bytes = Bytes::from_slice(env, segment);
    (prefix_bytes, (segment_bytes, tag)).into_val(env)
}

/// Build a key using a Symbol prefix plus a variable-length byte segment.
fn build_symbol_key(env: &Env, prefix: Symbol, segment: &[u8]) -> Val {
    let segment_bytes = Bytes::from_slice(env, segment);
    (prefix, segment_bytes).into_val(env)
}

/// Serialize a `Val` to its canonical XDR byte representation.
fn serialize(env: &Env, val: &Val) -> Vec<u8> {
    let mut out = Vec::new();
    soroban_sdk::xdr::ToXdr::to_xdr(val, env).copy_into_slice(&mut out);
    out
}

/// Check that `a` is not a byte-prefix of `b` (and vice versa) unless they are equal.
fn assert_prefix_free(a: &[u8], b: &[u8]) {
    if a == b {
        return;
    }
    let shorter = if a.len() <= b.len() { a } else { b };
    let longer = if a.len() <= b.len() { b } else { a };
    assert!(
        !longer.starts_with(shorter),
        "prefix-free violation: {:?} is a byte-prefix of {:?}",
        shorter,
        longer
    );
}

/// Deterministic pseudo-random generator (xorshift64*) so the fuzz input drives
/// reproducible key generation.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn next_bytes(&mut self, max_len: usize) -> Vec<u8> {
        let len = (self.next_u32() as usize) % (max_len + 1);
        let mut v = Vec::with_capacity(len);
        for _ in 0..len {
            v.push((self.next_u32() & 0xFF) as u8);
        }
        v
    }
}

/// Deterministic collision-resistance loop driven by the fuzz input.
///
/// Generates up to `MAX_PAIRS` key pairs and asserts:
///  * distinct inputs never serialize to identical bytes;
///  * no serialized key is a byte-prefix of another distinct serialized key.
fn deterministic_collision_check(env: &Env, seed: u64, pairs: u32) {
    let mut rng = Rng::new(seed);
    let mut seen: std::collections::HashSet<Vec<u8>> = std::collections::HashSet::new();
    let mut serialized: Vec<Vec<u8>> = Vec::new();

    let count = pairs.min(MAX_PAIRS);
    for _ in 0..count {
        let prefix = rng.next_bytes(8);
        let segment = rng.next_bytes(16);
        let tag = rng.next_u32();

        let key_a = build_bytes_key(env, &prefix, &segment);
        let key_b = build_nested_key(env, &prefix, &segment, tag);

        let bytes_a = serialize(env, &key_a);
        let bytes_b = serialize(env, &key_b);

        // Distinct inputs must not collide.
        assert!(
            seen.insert(bytes_a.clone()),
            "collision detected for bytes key: {:?}",
            bytes_a
        );
        assert!(
            seen.insert(bytes_b.clone()),
            "collision detected for nested key: {:?}",
            bytes_b
        );

        // Prefix-free check against previously observed serialized keys.
        for prev in &serialized {
            assert_prefix_free(prev, &bytes_a);
            assert_prefix_free(prev, &bytes_b);
        }

        serialized.push(bytes_a);
        serialized.push(bytes_b);
    }
}

fuzz_target!(|data: &[u8]| {
    let env = Env::default();

    // Derive a seed and pair count from the fuzz input.
    let mut seed: u64 = 0;
    for (i, b) in data.iter().take(8).enumerate() {
        seed |= (*b as u64) << (i * 8);
    }
    let pair_count = if data.len() >= 12 {
        u32::from_le_bytes([data[8], data[9], data[10], data[11]])
    } else {
        0
    };

    // Split the remaining input into prefix and segment slices.
    let rest = if data.len() > 12 { &data[12..] } else { &data[..] };
    let split = if rest.is_empty() { 0 } else { rest.len() / 2 };
    let prefix = &rest[..split];
    let segment = &rest[split..];

    // 1. Direct fuzz-driven composite keys.
    let key_bytes = build_bytes_key(&env, prefix, segment);
    let key_nested = build_nested_key(&env, prefix, segment, 0);
    let key_symbol = build_symbol_key(&env, symbol_short!("pref"), segment);

    let ser_bytes = serialize(&env, &key_bytes);
    let ser_nested = serialize(&env, &key_nested);
    let ser_symbol = serialize(&env, &key_symbol);

    // Distinct key shapes must not collide with each other.
    assert_ne!(ser_bytes, ser_nested, "bytes and nested keys collided");
    assert_ne!(ser_bytes, ser_symbol, "bytes and symbol keys collided");
    assert_ne!(ser_nested, ser_symbol, "nested and symbol keys collided");

    // Prefix-free guarantees across the generated keys.
    assert_prefix_free(&ser_bytes, &ser_nested);
    assert_prefix_free(&ser_bytes, &ser_symbol);
    assert_prefix_free(&ser_nested, &ser_symbol);

    // 2. Delimiter-collision regression: ("ab", "c") vs ("a", "bc") must differ.
    let k1 = build_bytes_key(&env, b"ab", b"c");
    let k2 = build_bytes_key(&env, b"a", b"bc");
    let s1 = serialize(&env, &k1);
    let s2 = serialize(&env, &k2);
    assert_ne!(s1, s2, "delimiter collision between ('ab','c') and ('a','bc')");
    assert_prefix_free(&s1, &s2);

    // 3. Deterministic loop mode for the 1,000,000-pair acceptance criterion.
    //    Only run the full loop when the fuzz input requests it (pair_count > 0)
    //    to keep per-iteration cost bounded during fuzzing.
    if pair_count > 0 {
        deterministic_collision_check(&env, seed, pair_count);
    }
});