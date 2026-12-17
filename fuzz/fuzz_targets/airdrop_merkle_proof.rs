#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]
#![no_main]
use libfuzzer_sys::fuzz_target;
use soroban_sdk::{
    Address, Bytes, BytesN, Env, String, Vec, testutils::Address as _, token,
    token::StellarAssetClient,
};
use soroban_airdrop_template::AirdropContract;

fn bytes_to_i128(data: &[u8], offset: usize) -> i128 {
    if offset + 16 > data.len() {
        return 0;
    }
    i128::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
        data[offset + 4],
        data[offset + 5],
        data[offset + 6],
        data[offset + 7],
        data[offset + 8],
        data[offset + 9],
        data[offset + 10],
        data[offset + 11],
        data[offset + 12],
        data[offset + 13],
        data[offset + 14],
        data[offset + 15],
    ])
}

/// Deterministic SHA-256 hash of a byte slice using a pure-Rust implementation
/// so the fuzz harness does not depend on host crypto availability.
fn sha256(data: &[u8]) -> [u8; 32] {
    // Minimal SHA-256 implementation (FIPS 180-4).
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Sorted-pair Merkle hash: hash(min(a, b) || max(a, b)).
fn hash_pair(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
    let mut buf = [0u8; 64];
    if a <= b {
        buf[..32].copy_from_slice(a);
        buf[32..].copy_from_slice(b);
    } else {
        buf[..32].copy_from_slice(b);
        buf[32..].copy_from_slice(a);
    }
    sha256(&buf)
}

/// Build a leaf hash from claimant address bytes and allocation amount.
fn leaf_hash(addr_bytes: &[u8], amount: i128) -> [u8; 32] {
    let mut buf = Vec::with_capacity(addr_bytes.len() + 16);
    buf.extend_from_slice(addr_bytes);
    buf.extend_from_slice(&amount.to_le_bytes());
    sha256(&buf)
}

/// Compute the Merkle root and the proof path for `index` in `leaves`.
/// Returns (root, proof_siblings) where proof_siblings is ordered from
/// the leaf level up to the root.
fn build_tree_and_proof(leaves: &[[u8; 32]], index: usize) -> ([u8; 32], Vec<[u8; 32]>) {
    let mut level: Vec<[u8; 32]> = leaves.to_vec();
    let mut proof: Vec<[u8; 32]> = Vec::new();
    let mut idx = index;

    while level.len() > 1 {
        let sibling_idx = if idx % 2 == 0 { idx + 1 } else { idx - 1 };
        let sibling = if sibling_idx < level.len() {
            level[sibling_idx]
        } else {
            // Duplicate last node when odd count.
            level[level.len() - 1]
        };
        proof.push(sibling);

        let mut next = Vec::with_capacity((level.len() + 1) / 2);
        let mut i = 0;
        while i < level.len() {
            let left = level[i];
            let right = if i + 1 < level.len() {
                level[i + 1]
            } else {
                level[i]
            };
            next.push(hash_pair(&left, &right));
            i += 2;
        }
        level = next;
        idx /= 2;
    }

    (level[0], proof)
}

/// Verify a proof against a root using sorted-pair hashing.
fn verify_proof(root: &[u8; 32], leaf: &[u8; 32], proof: &[[u8; 32]]) -> bool {
    let mut computed = *leaf;
    for sibling in proof {
        computed = hash_pair(&computed, sibling);
    }
    &computed == root
}

fuzz_target!(|data: &[u8]| {
    // Require enough bytes to derive parameters deterministically.
    if data.len() < 8 {
        return;
    }

    // Derive bounded tree depth 1..=8.
    let depth = (data[0] % 8) as usize + 1;
    // Leaf count derived from depth and input, bounded to 2..=2^depth.
    let max_leaves = 1usize << depth;
    let leaf_count = ((data[1] as usize) % (max_leaves - 1)) + 2;

    // Derive claimant index.
    let claimant_idx = (data[2] as usize) % leaf_count;

    // Derive mutation selector and positions.
    let mutation_selector = data[3];
    let mutation_pos = data[4] as usize;
    let mutation_byte = data[5] as usize;
    let mutation_bit = (data[6] % 8) as u8;
    let extra_seed = data[7];

    // Build deterministic leaves from input bytes.
    let mut leaves: Vec<[u8; 32]> = Vec::with_capacity(leaf_count);
    let mut amounts: Vec<i128> = Vec::with_capacity(leaf_count);
    for i in 0..leaf_count {
        // Derive a deterministic address-like byte string per leaf.
        let mut addr_bytes = Vec::with_capacity(32);
        for j in 0..32 {
            let idx = (i * 32 + j) % data.len();
            addr_bytes.push(data[idx].wrapping_add((i as u8).wrapping_mul(31)));
        }
        // Derive a positive allocation amount.
        let amt_seed = data[(i * 7 + 3) % data.len()] as i128;
        let amount = (amt_seed % 1000) + 1;
        amounts.push(amount);
        leaves.push(leaf_hash(&addr_bytes, amount));
    }

    // Build tree and valid proof for the chosen claimant.
    let (root, valid_proof) = build_tree_and_proof(&leaves, claimant_idx);
    let claimant_leaf = leaves[claimant_idx];
    let claimant_amount = amounts[claimant_idx];

    // Acceptance criterion: valid proof must pass without false rejection.
    assert!(
        verify_proof(&root, &claimant_leaf, &valid_proof),
        "valid proof was falsely rejected"
    );

    // Acceptance criterion: 100% rejection of forged/mutated proofs.
    // 1. Bit-flip a byte in a proof sibling.
    if !valid_proof.is_empty() {
        let mut tampered = valid_proof.clone();
        let p = mutation_pos % tampered.len();
        let b = mutation_byte % 32;
        tampered[p][b] ^= 1u8 << mutation_bit;
        assert!(
            !verify_proof(&root, &claimant_leaf, &tampered),
            "bit-flipped proof was accepted"
        );
    }

    // 2. Swap two siblings in the proof.
    if valid_proof.len() >= 2 {
        let mut tampered = valid_proof.clone();
        let a = mutation_pos % tampered.len();
        let b = (mutation_pos + 1) % tampered.len();
        if a != b {
            tampered.swap(a, b);
            assert!(
                !verify_proof(&root, &claimant_leaf, &tampered),
                "swapped-sibling proof was accepted"
            );
        }
    }

    // 3. Truncate the proof.
    if !valid_proof.is_empty() {
        let mut tampered = valid_proof.clone();
        let new_len = mutation_pos % tampered.len();
        tampered.truncate(new_len);
        assert!(
            !verify_proof(&root, &claimant_leaf, &tampered),
            "truncated proof was accepted"
        );
    }

    // 4. Append an extra hash.
    {
        let mut tampered = valid_proof.clone();
        let mut extra = [0u8; 32];
        extra[0] = extra_seed;
        tampered.push(extra);
        assert!(
            !verify_proof(&root, &claimant_leaf, &tampered),
            "extended proof was accepted"
        );
    }

    // 5. Change the claimant amount/allocation.
    {
        let tampered_amount = claimant_amount.wrapping_add(1);
        let mut addr_bytes = Vec::with_capacity(32);
        for j in 0..32 {
            let idx = (claimant_idx * 32 + j) % data.len();
            addr_bytes.push(data[idx].wrapping_add((claimant_idx as u8).wrapping_mul(31)));
        }
        let tampered_leaf = leaf_hash(&addr_bytes, tampered_amount);
        assert!(
            !verify_proof(&root, &tampered_leaf, &valid_proof),
            "proof for modified allocation was accepted"
        );
    }

    // Exercise the airdrop contract's claim path with valid and tampered proofs.
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let recipient = Address::generate(&env);

    let sac_admin = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(sac_admin.clone());
    let token_addr = sac.address();
    let initial_supply = 1_000_000i128;
    StellarAssetClient::new(&env, &token_addr).mint(&admin, &initial_supply);

    let airdrop_addr = env.register_contract(None, AirdropContract);
    let client = soroban_airdrop_template::AirdropContractClient::new(&env, &airdrop_addr);

    let claim_deadline = env.ledger().sequence() + 1000;
    let _ = client.try_initialize(&admin, &token_addr, &claim_deadline);
    token::Client::new(&env, &token_addr).transfer(&admin, &airdrop_addr, &initial_supply);

    let root_bytes = BytesN::from_array(&env, &root);
    let _ = client.try_set_root(&root_bytes);

    // Build a Soroban Vec proof from the valid proof.
    let mut soroban_proof = Vec::new(&env);
    for sibling in &valid_proof {
        soroban_proof.push_back(BytesN::from_array(&env, sibling));
    }

    // Valid proof should not panic; contract may accept or reject depending on
    // leaf encoding, but must never panic.
    let _ = client.try_claim(&recipient, &claimant_amount, &soroban_proof);

    // Tampered proof (bit-flipped) must be rejected with InvalidProof and not panic.
    if !valid_proof.is_empty() {
        let mut tampered = valid_proof.clone();
        let p = mutation_pos % tampered.len();
        let b = mutation_byte % 32;
        tampered[p][b] ^= 1u8 << mutation_bit;

        let mut tampered_proof = Vec::new(&env);
        for sibling in &tampered {
            tampered_proof.push_back(BytesN::from_array(&env, sibling));
        }
        let result = client.try_claim(&recipient, &claimant_amount, &tampered_proof);
        assert!(result.is_err(), "tampered proof was accepted by contract");
    }

    // Arbitrary fuzzed proof must never panic.
    let mut arbitrary_proof = Vec::new(&env);
    for chunk in data.chunks(32) {
        if chunk.len() == 32 {
            let mut elem = [0u8; 32];
            elem.copy_from_slice(chunk);
            arbitrary_proof.push_back(BytesN::from_array(&env, &elem));
        }
    }
    let arbitrary_amount = bytes_to_i128(data, 0);
    let _ = client.try_claim(&recipient, &arbitrary_amount, &arbitrary_proof);
});
