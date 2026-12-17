#![no_main]

use libfuzzer_sys::fuzz_target;

use auction::dutch::{price_at, DutchConfig};

fuzz_target!(|data: &[u8]| {
    // Need enough bytes to decode all parameters.
    if data.len() < 32 {
        return;
    }

    let start_price = u64::from_le_bytes(data[0..8].try_into().unwrap());
    let floor_price = u64::from_le_bytes(data[8..16].try_into().unwrap());
    let start_ledger = u64::from_le_bytes(data[16..24].try_into().unwrap());
    let duration_ledgers = u64::from_le_bytes(data[24..32].try_into().unwrap());

    // Enforce invariants on the generated inputs:
    // 0 <= floor_price < start_price and duration_ledgers > 0.
    if start_price == 0 || floor_price >= start_price || duration_ledgers == 0 {
        return;
    }

    // Derive two ledger timestamps t1 and t2 with t2 >= t1.
    let (t1, t2) = if data.len() >= 48 {
        let a = u64::from_le_bytes(data[32..40].try_into().unwrap());
        let b = u64::from_le_bytes(data[40..48].try_into().unwrap());
        if a <= b {
            (a, b)
        } else {
            (b, a)
        }
    } else {
        // Fall back to deterministic timestamps derived from the config.
        let t1 = start_ledger;
        let t2 = start_ledger.saturating_add(duration_ledgers);
        (t1, t2)
    };

    let config = DutchConfig {
        start_price,
        floor_price,
        start_ledger,
        duration_ledgers,
    };

    let price_t1 = price_at(&config, t1);
    let price_t2 = price_at(&config, t2);

    // Monotonic non-increasing: price(t2) <= price(t1) for all t2 >= t1.
    assert!(
        price_t2 <= price_t1,
        "price decay must be monotonically non-increasing: price({}) = {} > price({}) = {}",
        t2,
        price_t2,
        t1,
        price_t1
    );

    // Both prices must lie within [floor_price, start_price].
    assert!(
        price_t1 >= floor_price && price_t1 <= start_price,
        "price({}) = {} out of bounds [{}, {}]",
        t1,
        price_t1,
        floor_price,
        start_price
    );
    assert!(
        price_t2 >= floor_price && price_t2 <= start_price,
        "price({}) = {} out of bounds [{}, {}]",
        t2,
        price_t2,
        floor_price,
        start_price
    );

    // At or before start_ledger, price equals start_price.
    if t1 <= start_ledger {
        assert_eq!(
            price_t1, start_price,
            "price({}) should equal start_price {} before auction starts",
            t1, start_price
        );
    }
    if t2 <= start_ledger {
        assert_eq!(
            price_t2, start_price,
            "price({}) should equal start_price {} before auction starts",
            t2, start_price
        );
    }

    // At or after start_ledger + duration_ledgers, price equals floor_price.
    let end_ledger = start_ledger.saturating_add(duration_ledgers);
    if t1 >= end_ledger {
        assert_eq!(
            price_t1, floor_price,
            "price({}) should equal floor_price {} after auction ends",
            t1, floor_price
        );
    }
    if t2 >= end_ledger {
        assert_eq!(
            price_t2, floor_price,
            "price({}) should equal floor_price {} after auction ends",
            t2, floor_price
        );
    }
});