//! Role-based access control with safe role renunciation (issue #1509).
//!
//! Roles are granular ([`Role::Admin`], [`Role::Minter`], [`Role::Pauser`],
//! [`Role::Auditor`], [`Role::Operator`], or an application-defined
//! [`Role::Custom`]). Every role has an *admin role* whose holders may grant
//! and revoke it. By default that is [`Role::Admin`]; [`set_role_admin`]
//! delegates it (e.g. let `Operator`s manage `Minter`s).
//!
//! | Function | Who must sign | Rule |
//! |----------|---------------|------|
//! | [`init_access_control`] | `admin` | once; seeds the first `Admin` |
//! | [`grant_role`] | `caller` | `caller` holds the role's admin role |
//! | [`revoke_role`] | `caller` | `caller` holds the role's admin role |
//! | [`renounce_role`] | `account` | only for yourself; never strands governance |
//! | [`renounce_admin_permanently`] | `account` | deliberate, irreversible handover to "no admin" |
//! | [`set_role_admin`] | `caller` | `caller` is an `Admin` |
//! | [`require_role`] | `account` | `account` holds the role |
//!
//! # Governance safety
//!
//! The member count of every role is tracked. Revoking or renouncing the
//! **last** `Admin` fails with [`AccessControlError::LastAdmin`], so a
//! mistaken call can never leave a contract without governance. A deployment
//! that *intends* to become admin-less (immutable after setup) calls
//! [`renounce_admin_permanently`], which spells that intent out at the call
//! site.
//!
//! Membership is stored in persistent storage (one entry per
//! `(role, account)` pair plus a counter per role), so it scales to many
//! members and survives independently of instance storage.

use soroban_sdk::{Address, Env, Symbol, contracterror, contracttype};

use crate::{LEDGER_BUMP_AMOUNT, LEDGER_LIFETIME_THRESHOLD};

/// A granular permission.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    /// Governs every role whose admin role has not been delegated.
    Admin,
    /// May mint / issue assets.
    Minter,
    /// May pause and unpause the contract.
    Pauser,
    /// Read-only oversight role (e.g. may trigger audits or snapshots).
    Auditor,
    /// Day-to-day operations (keepers, config updates).
    Operator,
    /// Application-defined role.
    Custom(u32),
}

/// Access-control errors.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum AccessControlError {
    /// The caller lacks the role required for this action.
    Unauthorized = 1,
    /// The account does not hold the role it tried to renounce / exercise.
    MissingRole = 2,
    /// The action would remove the last `Admin`.
    LastAdmin = 3,
    /// Access control has already been initialized.
    AlreadyInitialized = 4,
    /// A role member counter overflowed or underflowed.
    Overflow = 5,
}

mod keys {
    #![allow(missing_docs)]
    use super::Role;
    use soroban_sdk::{Address, contracttype};

    #[contracttype]
    #[derive(Clone)]
    pub enum RbacKey {
        /// `true` while `Address` holds `Role`.
        Member(Role, Address),
        /// Number of accounts holding `Role`.
        Count(Role),
        /// Role whose holders may grant / revoke `Role`.
        RoleAdmin(Role),
        /// Set once [`super::init_access_control`] has run.
        Initialized,
    }
}

use keys::RbacKey;

fn bump(env: &Env, key: &RbacKey) {
    env.storage()
        .persistent()
        .extend_ttl(key, LEDGER_LIFETIME_THRESHOLD, LEDGER_BUMP_AMOUNT);
}

/// Number of accounts currently holding `role`.
#[must_use]
pub fn role_member_count(env: &Env, role: Role) -> u32 {
    env.storage()
        .persistent()
        .get(&RbacKey::Count(role))
        .unwrap_or(0)
}

fn set_count(env: &Env, role: Role, count: u32) {
    let key = RbacKey::Count(role);
    env.storage().persistent().set(&key, &count);
    bump(env, &key);
}

/// Whether `account` holds `role`.
#[must_use]
pub fn has_role(env: &Env, role: Role, account: &Address) -> bool {
    env.storage()
        .persistent()
        .get(&RbacKey::Member(role, account.clone()))
        .unwrap_or(false)
}

/// The role whose holders may grant and revoke `role` (default: `Admin`).
#[must_use]
pub fn get_role_admin(env: &Env, role: Role) -> Role {
    env.storage()
        .persistent()
        .get(&RbacKey::RoleAdmin(role))
        .unwrap_or(Role::Admin)
}

/// Require that `account` signed this invocation and holds `role`.
///
/// # Errors
///
/// [`AccessControlError::Unauthorized`] if `account` lacks `role`.
pub fn require_role(env: &Env, role: Role, account: &Address) -> Result<(), AccessControlError> {
    account.require_auth();
    if has_role(env, role, account) {
        Ok(())
    } else {
        Err(AccessControlError::Unauthorized)
    }
}

/// Record `account` as a holder of `role`. Returns `false` if it already was.
fn add_member(env: &Env, role: Role, account: &Address) -> Result<bool, AccessControlError> {
    if has_role(env, role, account) {
        return Ok(false);
    }
    let count = role_member_count(env, role)
        .checked_add(1)
        .ok_or(AccessControlError::Overflow)?;
    let key = RbacKey::Member(role, account.clone());
    env.storage().persistent().set(&key, &true);
    bump(env, &key);
    set_count(env, role, count);
    Ok(true)
}

/// Remove `account` from `role`, refusing to remove the last `Admin` unless
/// `allow_last_admin` is set. Returns `false` if it was not a member.
fn remove_member(
    env: &Env,
    role: Role,
    account: &Address,
    allow_last_admin: bool,
) -> Result<bool, AccessControlError> {
    if !has_role(env, role, account) {
        return Ok(false);
    }
    let count = role_member_count(env, role);
    if role == Role::Admin && count <= 1 && !allow_last_admin {
        return Err(AccessControlError::LastAdmin);
    }
    let count = count.checked_sub(1).ok_or(AccessControlError::Overflow)?;
    env.storage()
        .persistent()
        .remove(&RbacKey::Member(role, account.clone()));
    set_count(env, role, count);
    Ok(true)
}

/// Seed `admin` as the first [`Role::Admin`]. Callable once.
///
/// # Errors
///
/// [`AccessControlError::AlreadyInitialized`] on a second call.
pub fn init_access_control(env: &Env, admin: &Address) -> Result<(), AccessControlError> {
    if env.storage().persistent().has(&RbacKey::Initialized) {
        return Err(AccessControlError::AlreadyInitialized);
    }
    admin.require_auth();
    env.storage().persistent().set(&RbacKey::Initialized, &true);
    bump(env, &RbacKey::Initialized);
    add_member(env, Role::Admin, admin)?;
    emit(env, "role_granted", role_admin_symbol(env), Role::Admin, admin, admin);
    Ok(())
}

/// Grant `role` to `account`. `caller` must sign and hold the role's admin
/// role. Returns `true` if the role was newly granted, `false` if `account`
/// already held it.
///
/// # Errors
///
/// [`AccessControlError::Unauthorized`] if `caller` lacks the admin role.
pub fn grant_role(
    env: &Env,
    caller: &Address,
    role: Role,
    account: &Address,
) -> Result<bool, AccessControlError> {
    require_role(env, get_role_admin(env, role), caller)?;
    let added = add_member(env, role, account)?;
    if added {
        emit(env, "role_granted", role_admin_symbol(env), role, account, caller);
    }
    Ok(added)
}

/// Revoke `role` from `account`. `caller` must sign and hold the role's admin
/// role. Returns `true` if the role was removed, `false` if `account` did not
/// hold it.
///
/// # Errors
///
/// - [`AccessControlError::Unauthorized`] if `caller` lacks the admin role.
/// - [`AccessControlError::LastAdmin`] if this would remove the last `Admin`.
pub fn revoke_role(
    env: &Env,
    caller: &Address,
    role: Role,
    account: &Address,
) -> Result<bool, AccessControlError> {
    require_role(env, get_role_admin(env, role), caller)?;
    let removed = remove_member(env, role, account, false)?;
    if removed {
        emit(env, "role_revoked", role_admin_symbol(env), role, account, caller);
    }
    Ok(removed)
}

/// Give up `role` held by `account`. Only `account` itself can renounce, so a
/// compromised or departing key can always shed its own privileges without
/// needing an admin.
///
/// # Errors
///
/// - [`AccessControlError::MissingRole`] if `account` does not hold `role`.
/// - [`AccessControlError::LastAdmin`] if `account` is the last `Admin`; use
///   [`renounce_admin_permanently`] to intentionally leave the contract
///   without an admin.
pub fn renounce_role(env: &Env, account: &Address, role: Role) -> Result<(), AccessControlError> {
    account.require_auth();
    if !remove_member(env, role, account, false)? {
        return Err(AccessControlError::MissingRole);
    }
    emit(env, "role_renounced", role_admin_symbol(env), role, account, account);
    Ok(())
}

/// Renounce `Admin` even if `account` is the last one, leaving every
/// `Admin`-governed role permanently frozen in its current membership.
///
/// This is irreversible and exists for contracts that should become
/// immutable after setup. Prefer [`renounce_role`] in every other case.
///
/// # Errors
///
/// [`AccessControlError::MissingRole`] if `account` is not an `Admin`.
pub fn renounce_admin_permanently(env: &Env, account: &Address) -> Result<(), AccessControlError> {
    account.require_auth();
    if !remove_member(env, Role::Admin, account, true)? {
        return Err(AccessControlError::MissingRole);
    }
    emit(
        env,
        "admin_renounced_permanently",
        role_admin_symbol(env),
        Role::Admin,
        account,
        account,
    );
    Ok(())
}

/// Make holders of `admin_role` the managers of `role`. `caller` must sign
/// and be an `Admin`.
///
/// # Errors
///
/// [`AccessControlError::Unauthorized`] if `caller` is not an `Admin`.
pub fn set_role_admin(
    env: &Env,
    caller: &Address,
    role: Role,
    admin_role: Role,
) -> Result<(), AccessControlError> {
    require_role(env, Role::Admin, caller)?;
    let key = RbacKey::RoleAdmin(role);
    env.storage().persistent().set(&key, &admin_role);
    bump(env, &key);
    env.events().publish(
        (Symbol::new(env, "role_admin_changed"), role),
        (admin_role, caller.clone()),
    );
    Ok(())
}

fn role_admin_symbol(env: &Env) -> Symbol {
    Symbol::new(env, "rbac")
}

/// Publishes `(name, namespace, role, account)` → `sender`.
fn emit(env: &Env, name: &str, namespace: Symbol, role: Role, account: &Address, sender: &Address) {
    env.events().publish(
        (Symbol::new(env, name), namespace, role, account.clone()),
        sender.clone(),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use soroban_sdk::{contract, contractimpl, testutils::Address as _};

    #[contract]
    struct RbacHost;

    /// Thin entry points so authorization can be exercised for real.
    #[contractimpl]
    impl RbacHost {
        pub fn init(env: Env, admin: Address) -> Result<(), AccessControlError> {
            init_access_control(&env, &admin)
        }
        pub fn grant(
            env: Env,
            caller: Address,
            role: Role,
            account: Address,
        ) -> Result<bool, AccessControlError> {
            grant_role(&env, &caller, role, &account)
        }
        pub fn revoke(
            env: Env,
            caller: Address,
            role: Role,
            account: Address,
        ) -> Result<bool, AccessControlError> {
            revoke_role(&env, &caller, role, &account)
        }
        pub fn renounce(env: Env, account: Address, role: Role) -> Result<(), AccessControlError> {
            renounce_role(&env, &account, role)
        }
        pub fn renounce_forever(env: Env, account: Address) -> Result<(), AccessControlError> {
            renounce_admin_permanently(&env, &account)
        }
        pub fn set_admin_of(
            env: Env,
            caller: Address,
            role: Role,
            admin_role: Role,
        ) -> Result<(), AccessControlError> {
            set_role_admin(&env, &caller, role, admin_role)
        }
        pub fn mint(env: Env, minter: Address) -> Result<(), AccessControlError> {
            require_role(&env, Role::Minter, &minter)
        }
        pub fn has(env: Env, role: Role, account: Address) -> bool {
            has_role(&env, role, &account)
        }
        pub fn count(env: Env, role: Role) -> u32 {
            role_member_count(&env, role)
        }
    }

    struct Setup {
        env: Env,
        client: RbacHostClient<'static>,
        admin: Address,
        alice: Address,
        bob: Address,
    }

    fn setup() -> Setup {
        let env = Env::default();
        env.mock_all_auths();
        let client = RbacHostClient::new(&env, &env.register(RbacHost, ()));
        let admin = Address::generate(&env);
        client.init(&admin);
        Setup {
            alice: Address::generate(&env),
            bob: Address::generate(&env),
            env,
            client,
            admin,
        }
    }

    #[test]
    fn init_seeds_single_admin_once() {
        let s = setup();
        assert!(s.client.has(&Role::Admin, &s.admin));
        assert_eq!(s.client.count(&Role::Admin), 1);
        assert_eq!(
            s.client.try_init(&s.alice),
            Err(Ok(AccessControlError::AlreadyInitialized))
        );
    }

    #[test]
    fn admin_grants_and_revokes_granular_roles() {
        let s = setup();
        for role in [Role::Minter, Role::Pauser, Role::Auditor, Role::Custom(7)] {
            assert!(s.client.grant(&s.admin, &role, &s.alice));
            assert!(s.client.has(&role, &s.alice));
            assert!(!s.client.has(&role, &s.bob));
        }
        // Granting twice is idempotent.
        assert!(!s.client.grant(&s.admin, &Role::Minter, &s.alice));
        assert_eq!(s.client.count(&Role::Minter), 1);

        s.client.mint(&s.alice);
        assert!(s.client.revoke(&s.admin, &Role::Minter, &s.alice));
        assert!(!s.client.has(&Role::Minter, &s.alice));
        assert_eq!(s.client.count(&Role::Minter), 0);
        // Revoking an absent role is a no-op.
        assert!(!s.client.revoke(&s.admin, &Role::Minter, &s.alice));
        // Other roles are untouched.
        assert!(s.client.has(&Role::Pauser, &s.alice));
    }

    #[test]
    fn non_admin_cannot_grant_or_revoke() {
        let s = setup();
        assert_eq!(
            s.client.try_grant(&s.alice, &Role::Minter, &s.bob),
            Err(Ok(AccessControlError::Unauthorized))
        );
        s.client.grant(&s.admin, &Role::Minter, &s.bob);
        assert_eq!(
            s.client.try_revoke(&s.alice, &Role::Minter, &s.bob),
            Err(Ok(AccessControlError::Unauthorized))
        );
        // Holding a non-admin role does not confer admin powers.
        assert_eq!(
            s.client.try_grant(&s.bob, &Role::Minter, &s.alice),
            Err(Ok(AccessControlError::Unauthorized))
        );
    }

    #[test]
    fn role_check_rejects_accounts_without_role() {
        let s = setup();
        assert_eq!(
            s.client.try_mint(&s.alice),
            Err(Ok(AccessControlError::Unauthorized))
        );
        // Even an Admin needs the specific role.
        assert_eq!(
            s.client.try_mint(&s.admin),
            Err(Ok(AccessControlError::Unauthorized))
        );
    }

    #[test]
    fn missing_signature_is_rejected() {
        let s = setup();
        // Drop the blanket auth mock: the admin did not sign this call.
        s.env.set_auths(&[]);
        assert!(s.client.try_grant(&s.admin, &Role::Minter, &s.alice).is_err());
        s.env.mock_all_auths();
        assert!(!s.client.has(&Role::Minter, &s.alice));
    }

    #[test]
    fn holder_renounces_own_role() {
        let s = setup();
        s.client.grant(&s.admin, &Role::Pauser, &s.alice);
        s.client.renounce(&s.alice, &Role::Pauser);
        assert!(!s.client.has(&Role::Pauser, &s.alice));
        assert_eq!(
            s.client.try_renounce(&s.alice, &Role::Pauser),
            Err(Ok(AccessControlError::MissingRole))
        );
    }

    #[test]
    fn admin_renounces_when_another_admin_remains() {
        let s = setup();
        s.client.grant(&s.admin, &Role::Admin, &s.alice);
        assert_eq!(s.client.count(&Role::Admin), 2);

        s.client.renounce(&s.admin, &Role::Admin);
        assert!(!s.client.has(&Role::Admin, &s.admin));
        assert_eq!(s.client.count(&Role::Admin), 1);

        // The remaining admin still governs.
        assert!(s.client.grant(&s.alice, &Role::Minter, &s.bob));
        // The former admin no longer does.
        assert_eq!(
            s.client.try_grant(&s.admin, &Role::Minter, &s.bob),
            Err(Ok(AccessControlError::Unauthorized))
        );
    }

    #[test]
    fn last_admin_cannot_be_stranded() {
        let s = setup();
        assert_eq!(
            s.client.try_renounce(&s.admin, &Role::Admin),
            Err(Ok(AccessControlError::LastAdmin))
        );
        assert_eq!(
            s.client.try_revoke(&s.admin, &Role::Admin, &s.admin),
            Err(Ok(AccessControlError::LastAdmin))
        );
        assert!(s.client.has(&Role::Admin, &s.admin));
    }

    #[test]
    fn explicit_permanent_renunciation_leaves_no_admin() {
        let s = setup();
        s.client.grant(&s.admin, &Role::Minter, &s.alice);
        s.client.renounce_forever(&s.admin);

        assert_eq!(s.client.count(&Role::Admin), 0);
        assert_eq!(
            s.client.try_grant(&s.admin, &Role::Minter, &s.bob),
            Err(Ok(AccessControlError::Unauthorized))
        );
        // Existing role holders keep their roles.
        s.client.mint(&s.alice);
        assert_eq!(
            s.client.try_renounce_forever(&s.bob),
            Err(Ok(AccessControlError::MissingRole))
        );
    }

    #[test]
    fn delegated_role_admin_manages_role() {
        let s = setup();
        s.client.grant(&s.admin, &Role::Operator, &s.alice);
        s.client.set_admin_of(&s.admin, &Role::Minter, &Role::Operator);

        // Operators now manage minters...
        assert!(s.client.grant(&s.alice, &Role::Minter, &s.bob));
        assert!(s.client.revoke(&s.alice, &Role::Minter, &s.bob));
        // ...and only Admins may change role admins.
        assert_eq!(
            s.client.try_set_admin_of(&s.alice, &Role::Pauser, &Role::Operator),
            Err(Ok(AccessControlError::Unauthorized))
        );
    }
}
