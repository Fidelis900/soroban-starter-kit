// `#[contracterror]` and `#[contracttype]` generate undocumented items.
#![allow(missing_docs)]
//! Contract upgrade validation helpers.
//!
//! Before calling `env.deployer().update_current_contract_wasm(hash)`, every
//! contract in the workspace should validate the new WASM hash through the
//! helpers here.  Specifically:
//!
//! 1. The hash must not be all-zero (empty / unset).
//! 2. The hash must differ from the currently running version.
//! 3. The hash must match the expected interface hash stored on-chain, when
//!    one has been registered via [`set_interface_hash`].
//!
//! # Usage
//!
//! ```ignore
//! use soroban_common::upgrade::{validate_wasm_hash, set_interface_hash};
//! use soroban_common::errors::UpgradeError;
//! use soroban_sdk::{BytesN, Env};
//!
//! pub fn execute_upgrade(env: Env, new_hash: BytesN<32>) -> Result<(), UpgradeError> {
//!     validate_wasm_hash(&env, &new_hash)?;
//!     env.deployer().update_current_contract_wasm(new_hash);
//!     Ok(())
//! }
//! ```

use soroban_sdk::{BytesN, Env, contracttype};

use crate::errors::UpgradeError;

// ─── Storage key ─────────────────────────────────────────────────────────────

/// Instance-storage key used by the upgrade validation helpers.
#[contracttype]
#[derive(Clone)]
pub enum UpgradeKey {
    /// Stores the currently accepted interface hash (`BytesN<32>`).
    InterfaceHash,
    /// Stores the WASM hash of the currently deployed bytecode, so that
    /// `validate_wasm_hash` can reject same-version upgrades.
    CurrentWasmHash,
}

// ─── WASM hash guards ─────────────────────────────────────────────────────────

/// A zero-filled 32-byte array — represents an unset / empty WASM hash.
const ZERO_HASH: [u8; 32] = [0u8; 32];

/// Returns `true` if every byte of `hash` is zero.
#[inline]
#[must_use]
fn is_zero_hash(hash: &BytesN<32>) -> bool {
    hash.to_array() == ZERO_HASH
}

/// Returns `true` if `hash` starts with the ELF magic bytes `0x7F 0x45 0x4C
/// 0x46` (i.e. `\x7fELF`).  Soroban WASM contracts are compiled to WebAssembly
/// and **not** ELF, so this pattern indicates a corrupted or mismatched binary.
///
/// We also reject inputs where the first four bytes are all zero (a corrupted
/// or truncated WASM header).
#[inline]
#[must_use]
fn has_malformed_header(hash: &BytesN<32>) -> bool {
    let arr = hash.to_array();
    // ELF magic bytes: should not appear in a WASM hash.
    let is_elf = arr[0] == 0x7F && arr[1] == 0x45 && arr[2] == 0x4C && arr[3] == 0x46;
    // All-zero prefix: indicative of a truncated or uninitialized hash.
    let zero_prefix = arr[0] == 0 && arr[1] == 0 && arr[2] == 0 && arr[3] == 0;
    is_elf || zero_prefix
}

// ─── Public API ───────────────────────────────────────────────────────────────

/// Validates that `new_hash` is an acceptable WASM hash for a contract upgrade.
///
/// Performs the following checks in order:
///
/// 1. **Non-empty**: the hash must not be all-zero bytes.
/// 2. **Non-malformed**: the hash must not carry ELF or other obviously
///    corrupted header bytes.
/// 3. **Different version**: the hash must differ from the value stored under
///    [`UpgradeKey::CurrentWasmHash`] in instance storage (if any).
/// 4. **Interface match**: if an interface hash has been registered via
///    [`set_interface_hash`], the new hash must equal it.
///
/// # Errors
///
/// | Error                          | Condition                                     |
/// |--------------------------------|-----------------------------------------------|
/// | [`UpgradeError::EmptyWasmHash`] | All 32 bytes are zero.                       |
/// | [`UpgradeError::MalformedWasm`] | First 4 bytes look like ELF or zero-prefix.  |
/// | [`UpgradeError::SameVersion`]   | Identical to the tracked current hash.       |
/// | [`UpgradeError::InterfaceMismatch`] | Mismatches the registered interface hash. |
///
/// # Examples
///
/// ```ignore
/// use soroban_common::upgrade::validate_wasm_hash;
/// use soroban_sdk::{BytesN, Env};
///
/// pub fn upgrade(env: Env, new_hash: BytesN<32>) -> Result<(), UpgradeError> {
///     validate_wasm_hash(&env, &new_hash)?;
///     env.deployer().update_current_contract_wasm(new_hash.clone());
///     // Persist the new hash so future upgrades detect same-version.
///     soroban_common::upgrade::commit_wasm_hash(&env, &new_hash);
///     Ok(())
/// }
/// ```
pub fn validate_wasm_hash(env: &Env, new_hash: &BytesN<32>) -> Result<(), UpgradeError> {
    // 1. Reject empty hash.
    if is_zero_hash(new_hash) {
        return Err(UpgradeError::EmptyWasmHash);
    }

    // 2. Reject malformed / corrupted hash.
    if has_malformed_header(new_hash) {
        return Err(UpgradeError::MalformedWasm);
    }

    // 3. Reject same-version upgrades.
    let current: Option<BytesN<32>> = env.storage().instance().get(&UpgradeKey::CurrentWasmHash);
    if let Some(ref cur) = current {
        if cur == new_hash {
            return Err(UpgradeError::SameVersion);
        }
    }

    // 4. Interface hash check (optional — only enforced if one was registered).
    let interface: Option<BytesN<32>> = env.storage().instance().get(&UpgradeKey::InterfaceHash);
    if let Some(ref iface) = interface {
        if iface != new_hash {
            return Err(UpgradeError::InterfaceMismatch);
        }
    }

    Ok(())
}

/// Persists `hash` as the currently deployed WASM hash.
///
/// Call this **after** a successful `env.deployer().update_current_contract_wasm()`
/// so that the next call to [`validate_wasm_hash`] can detect same-version
/// upgrades.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::upgrade::commit_wasm_hash;
///
/// // After deployer().update_current_contract_wasm(hash.clone());
/// commit_wasm_hash(&env, &hash);
/// ```
pub fn commit_wasm_hash(env: &Env, hash: &BytesN<32>) {
    env.storage()
        .instance()
        .set(&UpgradeKey::CurrentWasmHash, hash);
}

/// Registers an interface hash that all future upgrades must match.
///
/// Storing an interface hash on-chain allows governance or the contract owner
/// to mandate that any upgrade must deploy a specific WASM binary (or one that
/// satisfies a known interface fingerprint).
///
/// Pass `None` to clear the requirement and allow any valid WASM hash.
///
/// # Examples
///
/// ```ignore
/// use soroban_common::upgrade::set_interface_hash;
/// use soroban_sdk::BytesN;
///
/// // Lock down upgrades to a specific build.
/// let approved_hash = BytesN::from_array(&env, &[0xAB; 32]);
/// set_interface_hash(&env, Some(&approved_hash));
///
/// // Remove the restriction.
/// set_interface_hash(&env, None);
/// ```
pub fn set_interface_hash(env: &Env, hash: Option<&BytesN<32>>) {
    match hash {
        Some(h) => env.storage().instance().set(&UpgradeKey::InterfaceHash, h),
        None => env.storage().instance().remove(&UpgradeKey::InterfaceHash),
    }
}

/// Returns the currently registered interface hash, if any.
#[must_use]
pub fn get_interface_hash(env: &Env) -> Option<BytesN<32>> {
    env.storage().instance().get(&UpgradeKey::InterfaceHash)
}

/// Returns the tracked current WASM hash, if any.
#[must_use]
pub fn get_current_wasm_hash(env: &Env) -> Option<BytesN<32>> {
    env.storage().instance().get(&UpgradeKey::CurrentWasmHash)
}

// ─── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::{BytesN, Env};

    /// A minimal contract host needed to register a current contract address
    /// and to have a live instance storage.
    #[soroban_sdk::contract]
    struct UpgradeHost;

    // Helper: build a BytesN<32> from a single repeated byte.
    fn hash_from(byte: u8) -> [u8; 32] {
        [byte; 32]
    }

    // ── Empty / zero hash ─────────────────────────────────────────────────

    #[test]
    fn rejects_zero_hash() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let zero = BytesN::from_array(&env, &ZERO_HASH);
            assert_eq!(validate_wasm_hash(&env, &zero), Err(UpgradeError::EmptyWasmHash));
        });
    }

    #[test]
    fn rejects_all_zero_hash_explicitly() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let zero = BytesN::from_array(&env, &[0u8; 32]);
            assert_eq!(validate_wasm_hash(&env, &zero), Err(UpgradeError::EmptyWasmHash));
        });
    }

    // ── Malformed hash ────────────────────────────────────────────────────

    #[test]
    fn rejects_elf_magic_bytes() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            // Build a hash whose first 4 bytes are the ELF magic.
            let mut arr = [0xABu8; 32];
            arr[0] = 0x7F;
            arr[1] = 0x45;
            arr[2] = 0x4C;
            arr[3] = 0x46;
            let elf = BytesN::from_array(&env, &arr);
            assert_eq!(validate_wasm_hash(&env, &elf), Err(UpgradeError::MalformedWasm));
        });
    }

    #[test]
    fn rejects_zero_prefix_hash() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            // First 4 bytes are zero but rest is non-zero — still malformed.
            let mut arr = [0xABu8; 32];
            arr[0] = 0;
            arr[1] = 0;
            arr[2] = 0;
            arr[3] = 0;
            let bad = BytesN::from_array(&env, &arr);
            assert_eq!(validate_wasm_hash(&env, &bad), Err(UpgradeError::MalformedWasm));
        });
    }

    // ── Same-version detection ────────────────────────────────────────────

    #[test]
    fn rejects_same_version() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let hash = BytesN::from_array(&env, &hash_from(0xAB));
            // Store it as the current version.
            commit_wasm_hash(&env, &hash);
            // Now try to upgrade to the same hash.
            assert_eq!(validate_wasm_hash(&env, &hash), Err(UpgradeError::SameVersion));
        });
    }

    #[test]
    fn accepts_different_version_after_commit() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let old = BytesN::from_array(&env, &hash_from(0xAA));
            let new = BytesN::from_array(&env, &hash_from(0xBB));
            commit_wasm_hash(&env, &old);
            assert!(validate_wasm_hash(&env, &new).is_ok());
        });
    }

    // ── Interface hash enforcement ────────────────────────────────────────

    #[test]
    fn accepts_hash_matching_interface() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let approved = BytesN::from_array(&env, &hash_from(0xCC));
            set_interface_hash(&env, Some(&approved));
            // No current hash stored — just interface check.
            assert!(validate_wasm_hash(&env, &approved).is_ok());
        });
    }

    #[test]
    fn rejects_hash_not_matching_interface() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let approved = BytesN::from_array(&env, &hash_from(0xCC));
            let unapproved = BytesN::from_array(&env, &hash_from(0xDD));
            set_interface_hash(&env, Some(&approved));
            assert_eq!(
                validate_wasm_hash(&env, &unapproved),
                Err(UpgradeError::InterfaceMismatch)
            );
        });
    }

    #[test]
    fn no_interface_hash_allows_any_valid_hash() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            // No interface hash registered.
            let hash = BytesN::from_array(&env, &hash_from(0xAB));
            assert!(validate_wasm_hash(&env, &hash).is_ok());
        });
    }

    #[test]
    fn clearing_interface_hash_allows_any_valid_hash() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let approved = BytesN::from_array(&env, &hash_from(0xCC));
            let other = BytesN::from_array(&env, &hash_from(0xDD));
            // Set then clear.
            set_interface_hash(&env, Some(&approved));
            set_interface_hash(&env, None);
            // Any valid hash should now be accepted.
            assert!(validate_wasm_hash(&env, &other).is_ok());
        });
    }

    // ── commit_wasm_hash round-trip ───────────────────────────────────────

    #[test]
    fn commit_and_get_round_trip() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let hash = BytesN::from_array(&env, &hash_from(0xAB));
            assert!(get_current_wasm_hash(&env).is_none());
            commit_wasm_hash(&env, &hash);
            assert_eq!(get_current_wasm_hash(&env), Some(hash));
        });
    }

    // ── set/get interface hash ────────────────────────────────────────────

    #[test]
    fn set_and_get_interface_hash() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let h = BytesN::from_array(&env, &hash_from(0xEE));
            assert!(get_interface_hash(&env).is_none());
            set_interface_hash(&env, Some(&h));
            assert_eq!(get_interface_hash(&env), Some(h.clone()));
            set_interface_hash(&env, None);
            assert!(get_interface_hash(&env).is_none());
        });
    }

    // ── Error priority: empty > malformed > same_version > interface ──────

    #[test]
    fn empty_hash_takes_priority_over_other_checks() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let zero = BytesN::from_array(&env, &ZERO_HASH);
            // Even with an interface hash and current hash set, empty wins.
            commit_wasm_hash(&env, &BytesN::from_array(&env, &hash_from(0xAA)));
            set_interface_hash(&env, Some(&BytesN::from_array(&env, &hash_from(0xBB))));
            assert_eq!(validate_wasm_hash(&env, &zero), Err(UpgradeError::EmptyWasmHash));
        });
    }

    // ── Complete lifecycle: validate → commit → reject same → accept next ─

    #[test]
    fn full_upgrade_lifecycle() {
        let env = Env::default();
        let id = env.register(UpgradeHost, ());
        env.as_contract(&id, || {
            let v1 = BytesN::from_array(&env, &hash_from(0x01));
            let v2 = BytesN::from_array(&env, &hash_from(0x02));
            let v3 = BytesN::from_array(&env, &hash_from(0x03));

            // First upgrade: no current hash — should pass.
            assert!(validate_wasm_hash(&env, &v1).is_ok());
            commit_wasm_hash(&env, &v1);

            // Re-upgrade to v1 — same version, should fail.
            assert_eq!(validate_wasm_hash(&env, &v1), Err(UpgradeError::SameVersion));

            // Upgrade to v2 — should pass.
            assert!(validate_wasm_hash(&env, &v2).is_ok());
            commit_wasm_hash(&env, &v2);

            // Upgrade to v3 — should pass.
            assert!(validate_wasm_hash(&env, &v3).is_ok());
        });
    }
}
