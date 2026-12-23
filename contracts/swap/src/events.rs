use soroban_sdk::{Address, BytesN, Env, Symbol, Vec};

pub fn initialized(env: &Env, admin: &Address, fee_bps: u32) {
    env.events()
        .publish((Symbol::new(env, "initialized"), admin.clone()), fee_bps);
}

pub fn fee_updated(env: &Env, admin: &Address, fee_bps: u32) {
    env.events()
        .publish((Symbol::new(env, "fee_updated"), admin.clone()), fee_bps);
}

pub fn swap_proposed(
    env: &Env,
    party_a: &Address,
    swap_id: u32,
    token_a: &Address,
    amount_a: i128,
    token_b: &Address,
    amount_b: i128,
    expires_at: u32,
    allowed_counterparty: &Option<Address>,
    allow_partial_fills: bool,
    hash_lock: &Option<BytesN<32>>,
) {
    env.events().publish(
        (Symbol::new(env, "proposed"), party_a.clone()),
        (
            swap_id,
            token_a.clone(),
            amount_a,
            token_b.clone(),
            amount_b,
            expires_at,
            allowed_counterparty.clone(),
            allow_partial_fills,
            hash_lock.clone(),
        ),
    );
}

pub fn swap_accepted(env: &Env, party_b: &Address, swap_id: u32, fill_amount_a: i128) {
    env.events().publish(
        (Symbol::new(env, "accepted"), party_b.clone()),
        (swap_id, fill_amount_a),
    );
}

pub fn swap_partially_filled(
    env: &Env,
    taker: &Address,
    swap_id: u32,
    fill_amount_a: i128,
    fill_amount_b: i128,
    remaining: i128,
) {
    env.events().publish(
        (Symbol::new(env, "partial_fill"), taker.clone()),
        (swap_id, fill_amount_a, fill_amount_b, remaining),
    );
}

pub fn referral_fee_paid(env: &Env, swap_id: u32, referrer: &Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "referral_fee"), referrer.clone()),
        (swap_id, amount),
    );
}

pub fn swap_cancelled(env: &Env, party_a: &Address, swap_id: u32) {
    env.events()
        .publish((Symbol::new(env, "cancelled"), party_a.clone()), swap_id);
}

pub fn swap_cancelled_batch(env: &Env, creator: &Address, swap_ids: &Vec<u32>) {
    env.events().publish(
        (Symbol::new(env, "cancelled_batch"), creator.clone()),
        swap_ids.clone(),
    );
}

pub fn flash_swap(
    env: &Env,
    caller: &Address,
    token_in: &Address,
    amount_in: i128,
    token_out: &Address,
    amount_out: i128,
    fee: i128,
) {
    env.events().publish(
        (Symbol::new(env, "flash_swap"), caller.clone()),
        (
            token_in.clone(),
            amount_in,
            token_out.clone(),
            amount_out,
            fee,
        ),
    );
}

pub fn liquidity_locked(env: &Env, dead_address: &Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "liquidity_locked"), dead_address.clone()),
        amount,
    );
}

pub fn cumulative_prices_updated(
    env: &Env,
    price_0_cumulative: i128,
    price_1_cumulative: i128,
    last_update_ledger: u32,
) {
    env.events().publish(
        (Symbol::new(env, "cum_prices"), ()),
        (price_0_cumulative, price_1_cumulative, last_update_ledger),
    );
}

pub fn swap_expired(
    env: &Env,
    swap_id: u32,
    creator: &Address,
    allowed_counterparty: &Option<Address>,
) {
    env.events().publish(
        (Symbol::new(env, "swap_expired"), creator.clone()),
        (swap_id, allowed_counterparty.clone()),
    );
}

pub fn basket_swap_proposed(env: &Env, party_a: &Address, swap_id: u32, expires_at: u32) {
    env.events().publish(
        (Symbol::new(env, "basket_proposed"), party_a.clone()),
        (swap_id, expires_at),
    );
}

pub fn basket_swap_accepted(env: &Env, party_b: &Address, swap_id: u32) {
    env.events().publish(
        (Symbol::new(env, "basket_accepted"), party_b.clone()),
        swap_id,
    );
}
