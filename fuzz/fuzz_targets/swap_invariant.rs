#![no_main]

use libfuzzer_sys::fuzz_target;

const BPS_DENOMINATOR: u128 = 10_000;
const MAX_FEE_BPS: u128 = 1_000; // cap fee at 10% to keep math sane
const MAX_RESERVE: u128 = 1_000_000_000_000; // 1e12
const MIN_RESERVE: u128 = 1_000;

/// Decode a u128 from the fuzzer data using up to 16 bytes (little-endian).
fn read_u128(data: &[u8], offset: &mut usize) -> u128 {
    let mut buf = [0u8; 16];
    let end = (*offset + 16).min(data.len());
    let len = end.saturating_sub(*offset);
    if len > 0 {
        buf[..len].copy_from_slice(&data[*offset..end]);
    }
    *offset = end;
    u128::from_le_bytes(buf)
}

/// Decode a single byte, returning 0 when exhausted.
fn read_u8(data: &[u8], offset: &mut usize) -> u8 {
    if *offset >= data.len() {
        return 0;
    }
    let b = data[*offset];
    *offset += 1;
    b
}

/// Constant-product swap math mirroring contracts/swap.
/// Returns `Some(amount_out)` when the swap is valid, `None` otherwise.
fn compute_amount_out(
    amount_in: u128,
    reserve_in: u128,
    reserve_out: u128,
    fee_bps: u128,
) -> Option<u128> {
    if amount_in == 0 || reserve_in == 0 || reserve_out == 0 {
        return None;
    }
    if fee_bps >= BPS_DENOMINATOR {
        return None;
    }

    // amount_in_with_fee = amount * (10_000 - fee_bps)
    let amount_in_with_fee = amount_in.checked_mul(BPS_DENOMINATOR - fee_bps)?;

    // numerator = amount_in_with_fee * reserve_out
    let numerator = amount_in_with_fee.checked_mul(reserve_out)?;

    // denominator = reserve_in * 10_000 + amount_in_with_fee
    let denominator = reserve_in
        .checked_mul(BPS_DENOMINATOR)?
        .checked_add(amount_in_with_fee)?;

    if denominator == 0 {
        return None;
    }

    let amount_out = numerator / denominator;
    if amount_out == 0 {
        return None;
    }
    Some(amount_out)
}

/// Apply a swap to the pool, returning the updated reserves on success.
fn apply_swap(
    reserve_a: u128,
    reserve_b: u128,
    amount_in: u128,
    fee_bps: u128,
    buy: bool,
) -> Option<(u128, u128)> {
    if buy {
        // Buy: token A in, token B out.
        let amount_out = compute_amount_out(amount_in, reserve_a, reserve_b, fee_bps)?;
        if amount_out >= reserve_b {
            return None;
        }
        let new_a = reserve_a.checked_add(amount_in)?;
        let new_b = reserve_b.checked_sub(amount_out)?;
        Some((new_a, new_b))
    } else {
        // Sell: token B in, token A out.
        let amount_out = compute_amount_out(amount_in, reserve_b, reserve_a, fee_bps)?;
        if amount_out >= reserve_a {
            return None;
        }
        let new_b = reserve_b.checked_add(amount_in)?;
        let new_a = reserve_a.checked_sub(amount_out)?;
        Some((new_a, new_b))
    }
}

fuzz_target!(|data: &[u8]| {
    let mut offset = 0usize;

    // Decode initial reserves in a bounded positive range.
    let raw_a = read_u128(data, &mut offset);
    let raw_b = read_u128(data, &mut offset);
    let mut reserve_a = MIN_RESERVE + (raw_a % (MAX_RESERVE - MIN_RESERVE + 1));
    let mut reserve_b = MIN_RESERVE + (raw_b % (MAX_RESERVE - MIN_RESERVE + 1));

    // Decode fee in bps, capped to a sane maximum.
    let raw_fee = read_u128(data, &mut offset);
    let fee_bps = raw_fee % (MAX_FEE_BPS + 1);

    // Initial invariant.
    let mut k_before = reserve_a
        .checked_mul(reserve_b)
        .expect("initial reserves must not overflow");

    // Process a sequence of buy/sell operations from the remaining bytes.
    while offset < data.len() {
        let op_byte = read_u8(data, &mut offset);
        let buy = (op_byte & 0x01) == 0;

        // Decode amount_in, bounded to a fraction of the input reserve to keep
        // the pool healthy and avoid draining it entirely.
        let raw_amount = read_u128(data, &mut offset);
        let reserve_in = if buy { reserve_a } else { reserve_b };
        let max_amount = reserve_in / 2;
        if max_amount == 0 {
            break;
        }
        let amount_in = 1 + (raw_amount % max_amount);

        match apply_swap(reserve_a, reserve_b, amount_in, fee_bps, buy) {
            Some((new_a, new_b)) => {
                // Reserves must remain positive.
                assert!(new_a > 0, "reserve_a must stay positive");
                assert!(new_b > 0, "reserve_b must stay positive");

                // Invariant k must be non-decreasing.
                let k_after = new_a
                    .checked_mul(new_b)
                    .expect("updated reserves must not overflow");
                assert!(
                    k_after >= k_before,
                    "invariant k decreased: before={} after={}",
                    k_before,
                    k_after
                );

                reserve_a = new_a;
                reserve_b = new_b;
                k_before = k_after;
            }
            None => {
                // Skip zero/invalid outputs; reserves unchanged.
                continue;
            }
        }
    }
});