//! Reentrancy guard macro and RAII lock for state-changing cross-contract
//! calls (issue #1510).
//!
//! [`NonReentrantLock`] is an RAII guard backed by a **temporary-storage** flag:
//!
//! - **Acquire** with [`NonReentrantLock::acquire`]. It returns
//!   `Err(ReentrancyError::Reentrant)` if the flag is already set.
//! - **Release on success and on `Err` returns**: the flag is removed when the
//!   guard is dropped, which happens on every exit path of the enclosing
//!   scope, including early `return Err(..)` and `?`.
//! - **Release on panic / trap**: a Soroban invocation that panics or traps
//!   is rolled back by the host, *including* the write that set the flag, so
//!   a failed call can never leave the lock held.
//! - **Self-healing**: the flag lives in temporary storage with a short TTL
//!   ([`LOCK_TTL_LEDGERS`]), so even a logic bug that leaked a lock could not
//!   wedge the contract for longer than that window.
//!
//! The [`non_reentrant!`](crate::non_reentrant) macro wraps a function body
//! in the guard and turns a reentrant entry into the caller's own error:
//!
//! ```ignore
//! use soroban_common::non_reentrant;
//!
//! pub fn withdraw(env: Env, to: Address) -> Result<(), MyError> {
//!     non_reentrant!(&env, MyError::Reentrant, {
//!         let amount = take_balance(&env, &to)?;          // effects
//!         token::Client::new(&env, &token).transfer(       // interaction
//!             &env.current_contract_address(), &to, &amount);
//!         Ok(())
//!     })
//! }
//! ```
//!
//! # Relationship to the Soroban host
//!
//! The Soroban host already rejects a contract re-entering itself through a
//! cross-contract call. The guard is defense in depth. It also covers
//! reentrancy the host cannot see: internal dispatch into another guarded
//! entry point within the same invocation (callbacks, hooks, batch
//! executors), and future host or `try_call` semantics.
//!
//! Every guarded function in a contract shares one lock slot by default
//! ([`DEFAULT_LOCK`]), which blocks *cross-function* reentrancy as well. Use
//! [`NonReentrantLock::acquire_scoped`] with a distinct `scope` when two
//! entry points must be lockable independently.

use soroban_sdk::{Env, contracterror};

/// Ledgers a lock entry survives in temporary storage. A lock only needs to
/// outlive a single invocation; this bound makes a leaked lock self-expire.
pub const LOCK_TTL_LEDGERS: u32 = 100;

/// Lock scope shared by [`NonReentrantLock::acquire`] and
/// [`non_reentrant!`](crate::non_reentrant).
pub const DEFAULT_LOCK: u32 = 0;

/// Error returned when a guarded entry point is re-entered.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum ReentrancyError {
    /// The lock is already held: a reentrant call was blocked.
    Reentrant = 1,
}

// `#[contracttype]` generates undocumented public items; keep them private.
mod keys {
    #![allow(missing_docs)]
    use soroban_sdk::contracttype;

    /// Temporary-storage key for a reentrancy lock scope.
    #[contracttype]
    #[derive(Clone)]
    pub enum LockKey {
        Lock(u32),
    }
}

use keys::LockKey;

/// RAII reentrancy lock. The lock is held while this value is alive and
/// released when it is dropped.
#[must_use = "the lock is released as soon as the guard is dropped"]
pub struct NonReentrantLock<'a> {
    env: &'a Env,
    scope: u32,
}

impl<'a> NonReentrantLock<'a> {
    /// Acquire the contract-wide lock ([`DEFAULT_LOCK`]).
    ///
    /// # Errors
    ///
    /// [`ReentrancyError::Reentrant`] if the lock is already held.
    pub fn acquire(env: &'a Env) -> Result<Self, ReentrancyError> {
        Self::acquire_scoped(env, DEFAULT_LOCK)
    }

    /// Acquire the lock for `scope`.
    ///
    /// # Errors
    ///
    /// [`ReentrancyError::Reentrant`] if the lock for `scope` is already held.
    pub fn acquire_scoped(env: &'a Env, scope: u32) -> Result<Self, ReentrancyError> {
        let key = LockKey::Lock(scope);
        let storage = env.storage().temporary();
        if storage.has(&key) {
            return Err(ReentrancyError::Reentrant);
        }
        storage.set(&key, &true);
        storage.extend_ttl(&key, LOCK_TTL_LEDGERS, LOCK_TTL_LEDGERS);
        Ok(Self { env, scope })
    }

    /// Whether the contract-wide lock is currently held.
    #[must_use]
    pub fn is_locked(env: &Env) -> bool {
        Self::is_locked_scoped(env, DEFAULT_LOCK)
    }

    /// Whether the lock for `scope` is currently held.
    #[must_use]
    pub fn is_locked_scoped(env: &Env, scope: u32) -> bool {
        env.storage().temporary().has(&LockKey::Lock(scope))
    }

    /// Release the lock before the end of the enclosing scope.
    pub fn release(self) {
        // Dropping `self` clears the flag.
    }
}

impl Drop for NonReentrantLock<'_> {
    fn drop(&mut self) {
        self.env
            .storage()
            .temporary()
            .remove(&LockKey::Lock(self.scope));
    }
}

/// Run `f` while holding the contract-wide lock, mapping a reentrant entry to
/// `on_reentry`. The lock is released whether `f` returns `Ok` or `Err`.
///
/// # Errors
///
/// `on_reentry` if the lock is already held, otherwise whatever `f` returns.
pub fn non_reentrant<T, E>(
    env: &Env,
    on_reentry: E,
    f: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let Ok(_lock) = NonReentrantLock::acquire(env) else {
        return Err(on_reentry);
    };
    f()
}

/// Guard a block against reentrancy.
///
/// `non_reentrant!(env, error, { body })` acquires the contract-wide
/// [`NonReentrantLock`]. If the lock is already held, it makes the enclosing
/// function `return Err(error.into())`. Otherwise it evaluates `body`, which
/// must produce a `Result`, and releases the lock on every exit path. A
/// `return` or `?` inside `body` leaves the *body*, not the enclosing
/// function, so the guard always runs its cleanup.
///
/// ```ignore
/// pub fn claim(env: Env, who: Address) -> Result<i128, MyError> {
///     non_reentrant!(&env, MyError::Reentrant, {
///         let amount = pending(&env, &who)?;
///         pay(&env, &who, amount);
///         Ok(amount)
///     })
/// }
/// ```
#[macro_export]
macro_rules! non_reentrant {
    ($env:expr, $err:expr, $body:block) => {{
        let __soroban_common_lock = match $crate::reentrancy::NonReentrantLock::acquire($env) {
            ::core::result::Result::Ok(lock) => lock,
            ::core::result::Result::Err(_) => {
                return ::core::result::Result::Err(::core::convert::Into::into($err));
            }
        };
        #[allow(clippy::redundant_closure_call)]
        let __soroban_common_result = (|| $body)();
        ::core::mem::drop(__soroban_common_lock);
        __soroban_common_result
    }};
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::panic,
        clippy::as_conversions,
        clippy::arithmetic_side_effects
    )]

    use super::*;
    use soroban_sdk::{contract, contracterror, contractimpl, contracttype};

    #[contracterror]
    #[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
    #[repr(u32)]
    enum VaultError {
        Reentrant = 1,
        Boom = 2,
    }

    #[contracttype]
    #[derive(Clone)]
    enum VaultKey {
        Counter,
        ReentryResult,
    }

    /// Mode for [`Vault::guarded`].
    const OK: u32 = 0;
    const FAIL: u32 = 1;
    const PANIC: u32 = 2;
    const REENTER: u32 = 3;

    #[contract]
    struct Vault;

    #[contractimpl]
    impl Vault {
        /// A state-changing, `non_reentrant!`-guarded entry point.
        pub fn guarded(env: Env, mode: u32) -> Result<u32, VaultError> {
            non_reentrant!(&env, VaultError::Reentrant, {
                let counter: u32 = env
                    .storage()
                    .instance()
                    .get(&VaultKey::Counter)
                    .unwrap_or(0)
                    + 1;
                env.storage().instance().set(&VaultKey::Counter, &counter);
                match mode {
                    FAIL => return Err(VaultError::Boom),
                    PANIC => panic!("boom"),
                    REENTER => {
                        // Re-enter the guarded path from inside the lock, as a
                        // callback or hook dispatching back into the contract
                        // would. It must be rejected without side effects.
                        let inner = Self::guarded(env.clone(), OK);
                        let code = match inner {
                            Ok(_) => 0u32,
                            Err(e) => e as u32,
                        };
                        env.storage()
                            .instance()
                            .set(&VaultKey::ReentryResult, &code);
                    }
                    _ => {}
                }
                Ok(counter)
            })
        }

        /// Same as `guarded`, using the function form instead of the macro.
        pub fn guarded_fn(env: Env, fail: bool) -> Result<(), VaultError> {
            non_reentrant(&env, VaultError::Reentrant, || {
                if fail { Err(VaultError::Boom) } else { Ok(()) }
            })
        }

        pub fn is_locked(env: Env) -> bool {
            NonReentrantLock::is_locked(&env)
        }

        pub fn counter(env: Env) -> u32 {
            env.storage()
                .instance()
                .get(&VaultKey::Counter)
                .unwrap_or(0)
        }

        pub fn reentry_result(env: Env) -> Option<u32> {
            env.storage().instance().get(&VaultKey::ReentryResult)
        }
    }

    fn setup() -> (Env, VaultClient<'static>) {
        let env = Env::default();
        let id = env.register(Vault, ());
        let client = VaultClient::new(&env, &id);
        (env, client)
    }

    #[test]
    fn reentrant_call_is_blocked_and_lock_released_afterwards() {
        let (_env, client) = setup();

        assert_eq!(client.guarded(&REENTER), 1);
        // The nested call was rejected with the caller's error...
        assert_eq!(client.reentry_result(), Some(VaultError::Reentrant as u32));
        // ...and had no effect: only the outer call incremented the counter.
        assert_eq!(client.counter(), 1);

        // The lock was released: normal calls succeed again.
        assert!(!client.is_locked());
        assert_eq!(client.guarded(&OK), 2);
        assert_eq!(client.guarded(&OK), 3);
    }

    #[test]
    fn lock_released_after_error_return() {
        let (_env, client) = setup();
        assert_eq!(client.try_guarded(&FAIL), Err(Ok(VaultError::Boom)));
        assert!(!client.is_locked());
        assert_eq!(client.guarded(&OK), 1); // failed call was rolled back
    }

    #[test]
    fn lock_released_after_panic() {
        let (_env, client) = setup();
        assert!(client.try_guarded(&PANIC).is_err());
        // The host rolled back the whole invocation, including the lock write.
        assert!(!client.is_locked());
        assert_eq!(client.counter(), 0);
        assert_eq!(client.guarded(&OK), 1);
    }

    #[test]
    fn macro_releases_lock_on_err_without_host_rollback() {
        // Calling the entry point as plain Rust inside the contract context
        // bypasses the host's rollback, so this checks the guard's own cleanup.
        let (env, client) = setup();
        env.as_contract(&client.address, || {
            assert_eq!(Vault::guarded(env.clone(), FAIL), Err(VaultError::Boom));
            assert!(!NonReentrantLock::is_locked(&env));
            assert_eq!(Vault::guarded(env.clone(), OK), Ok(2));
            assert!(!NonReentrantLock::is_locked(&env));
        });
    }

    #[test]
    fn function_form_releases_on_ok_and_err() {
        let (_env, client) = setup();
        client.guarded_fn(&false);
        assert!(!client.is_locked());
        assert_eq!(client.try_guarded_fn(&true), Err(Ok(VaultError::Boom)));
        assert!(!client.is_locked());
        client.guarded_fn(&false);
    }

    #[test]
    fn raii_lock_blocks_second_acquire_and_drop_releases() {
        let (env, client) = setup();
        env.as_contract(&client.address, || {
            let lock = NonReentrantLock::acquire(&env).unwrap();
            assert!(NonReentrantLock::is_locked(&env));
            assert_eq!(
                NonReentrantLock::acquire(&env).err(),
                Some(ReentrancyError::Reentrant)
            );
            drop(lock);
            assert!(!NonReentrantLock::is_locked(&env));
            let lock = NonReentrantLock::acquire(&env).unwrap();
            lock.release();
            assert!(!NonReentrantLock::is_locked(&env));
        });
    }

    #[test]
    fn scopes_are_independent() {
        let (env, client) = setup();
        env.as_contract(&client.address, || {
            let _a = NonReentrantLock::acquire_scoped(&env, 1).unwrap();
            let _b = NonReentrantLock::acquire_scoped(&env, 2).unwrap();
            assert!(NonReentrantLock::acquire_scoped(&env, 1).is_err());
            assert!(!NonReentrantLock::is_locked(&env));
        });
    }
}
