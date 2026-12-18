use crate::errors::EscrowError;
use crate::events;
use crate::storage::DataKey;
use soroban_sdk::{Address, Env, token};

pub fn require_admin(env: &Env) -> Result<Address, EscrowError> {
    soroban_common::try_get_admin(env).ok_or(EscrowError::NotInitialized)
}

pub fn transfer_token(env: &Env, from: &Address, to: &Address, amount: i128) {
    let token_contract: Address = soroban_common::get_instance(env, &DataKey::TokenContract);
    token::Client::new(env, &token_contract).transfer(from, to, &amount);
}

pub fn pause(env: &Env, caller: &Address) -> Result<(), EscrowError> {
    let admin = require_admin(env)?;
    if caller != &admin {
        return Err(EscrowError::Unauthorized);
    }
    soroban_common::set_instance(env, &DataKey::Paused, &true);
    events::paused(env, caller);
    Ok(())
}

pub fn unpause(env: &Env, caller: &Address) -> Result<(), EscrowError> {
    let admin = require_admin(env)?;
    if caller != &admin {
        return Err(EscrowError::Unauthorized);
    }
    soroban_common::set_instance(env, &DataKey::Paused, &false);
    events::unpaused(env, caller);
    Ok(())
}

pub fn set_fee_config(
    env: &Env,
    caller: &Address,
    fee_bps: u32,
    treasury: &Address,
) -> Result<(), EscrowError> {
    let admin = require_admin(env)?;
    if caller != &admin {
        return Err(EscrowError::Unauthorized);
    }
    if fee_bps > 10_000 {
        return Err(EscrowError::FeeTooHigh);
    }
    soroban_common::set_instance(env, &DataKey::FeeBps, &fee_bps);
    soroban_common::set_instance(env, &DataKey::Treasury, treasury);
    Ok(())
}

pub fn get_fee_config(env: &Env) -> Result<(u32, Address), EscrowError> {
    let fee_bps: u32 = soroban_common::get_instance(env, &DataKey::FeeBps);
    let treasury: Address = soroban_common::get_instance(env, &DataKey::Treasury);
    Ok((fee_bps, treasury))
}