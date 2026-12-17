#![no_main]

use libfuzzer_sys::fuzz_target;

/// High-precision integer square root reference using Newton's method on u128.
/// Returns floor(sqrt(n)).
fn reference_isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    // Initial guess: 2^(ceil(bits/2))
    let bits = 128 - n.leading_zeros();
    let mut x = 1u128 << ((bits + 1) / 2);
    loop {
        let y = (x + n / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// High-precision floating-point baseline using f64 sqrt, refined with
/// integer correction to guarantee floor(sqrt(n)) semantics.
fn baseline_isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    // f64 has 53 bits of mantissa; use it as an initial approximation then
    // correct with exact integer arithmetic to obtain the true floor sqrt.
    let approx = (n as f64).sqrt();
    let mut r = approx as u128;
    // Correct downward/upward to ensure r*r <= n < (r+1)*(r+1)
    while r > 0 && r.checked_mul(r).map_or(true, |sq| sq > n) {
        r -= 1;
    }
    while let Some(next) = r.checked_add(1) {
        match next.checked_mul(next) {
            Some(sq) if sq <= n => r = next,
            _ => break,
        }
    }
    r
}

/// Contract-style integer square root for u64 (mirrors isqrt_u64 / fixed_sqrt).
fn contract_isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = 1u64 << ((64 - n.leading_zeros() + 1) / 2);
    loop {
        let y = (x + n / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Contract-style integer square root for u128 (mirrors ballot quadratic-voting
/// sqrt path operating on u128 token allocations).
fn contract_isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let bits = 128 - n.leading_zeros();
    let mut x = 1u128 << ((bits + 1) / 2);
    loop {
        let y = (x + n / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Assert the contract implementation matches the high-precision baseline
/// within strictly less than 1 integer unit of absolute error.
fn check_u128(n: u128) {
    let contract = contract_isqrt_u128(n);
    let reference = reference_isqrt_u128(n);
    let baseline = baseline_isqrt_u128(n);

    // Absolute error against the exact integer reference must be < 1 unit,
    // i.e. the contract result must equal the exact floor sqrt.
    let err_ref = contract.abs_diff(reference);
    assert!(
        err_ref < 1,
        "contract isqrt_u128({n}) = {contract}, reference = {reference}, abs error = {err_ref}"
    );

    // Absolute error against the floating-point baseline must also be < 1 unit.
    let err_base = contract.abs_diff(baseline);
    assert!(
        err_base < 1,
        "contract isqrt_u128({n}) = {contract}, baseline = {baseline}, abs error = {err_base}"
    );

    // Sanity: contract result squared must not exceed n, and (result+1)^2 must exceed n.
    if let Some(sq) = contract.checked_mul(contract) {
        assert!(sq <= n, "contract isqrt_u128({n}) = {contract} squared exceeds input");
    }
    if let Some(next) = contract.checked_add(1) {
        if let Some(sq) = next.checked_mul(next) {
            assert!(sq > n, "contract isqrt_u128({n}) = {contract} is not maximal");
        }
    }
}

/// Assert the u64 contract implementation matches the high-precision baseline.
fn check_u64(n: u64) {
    let contract = contract_isqrt_u64(n);
    let reference = reference_isqrt_u128(n as u128) as u64;
    let baseline = baseline_isqrt_u128(n as u128) as u64;

    let err_ref = contract.abs_diff(reference);
    assert!(
        err_ref < 1,
        "contract isqrt_u64({n}) = {contract}, reference = {reference}, abs error = {err_ref}"
    );

    let err_base = contract.abs_diff(baseline);
    assert!(
        err_base < 1,
        "contract isqrt_u64({n}) = {contract}, baseline = {baseline}, abs error = {err_base}"
    );
}

fuzz_target!(|data: &[u8]| {
    // Interpret input as up to two u128 values (32 bytes total).
    let mut buf = [0u8; 32];
    let len = data.len().min(32);
    buf[..len].copy_from_slice(&data[..len]);

    let a = u128::from_le_bytes(buf[..16].try_into().unwrap());
    let b = u128::from_le_bytes(buf[16..32].try_into().unwrap());

    // Fuzz the raw interpreted values.
    check_u128(a);
    check_u128(b);

    // Also fuzz the u64 truncations.
    check_u64(a as u64);
    check_u64(b as u64);

    // Explicitly validate boundary cases.
    check_u128(0);
    check_u128(1);
    check_u128(2);
    check_u128(3);
    check_u128(4);
    check_u128(u128::MAX);
    check_u128(u128::MAX - 1);
    check_u128(u128::MAX - 2);
    check_u128(u128::MAX / 2);
    check_u128(u128::MAX / 2 + 1);

    // Validate values adjacent to perfect squares derived from fuzz input.
    let root = reference_isqrt_u128(a);
    if root > 0 {
        let sq = root.saturating_mul(root);
        check_u128(sq);
        check_u128(sq.saturating_sub(1));
        check_u128(sq.saturating_add(1));
    }
    if let Some(next) = root.checked_add(1) {
        if let Some(sq) = next.checked_mul(next) {
            check_u128(sq);
            check_u128(sq.saturating_sub(1));
        }
    }

    // Validate near-maximum perfect squares.
    let max_root = reference_isqrt_u128(u128::MAX);
    let max_sq = max_root.saturating_mul(max_root);
    check_u128(max_sq);
    check_u128(max_sq.saturating_sub(1));
    check_u128(max_sq.saturating_add(1));

    // Validate u64 boundaries.
    check_u64(0);
    check_u64(1);
    check_u64(u64::MAX);
    check_u64(u64::MAX - 1);
});