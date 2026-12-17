/**
 * @file sdk/errors.ts
 *
 * Standardized error code mapping for all Soroban Starter Kit contracts.
 *
 * This file is generated from the numeric ranges defined in
 * `contracts/common/src/errors.rs`.  Every discriminant here corresponds
 * exactly to a `CommonError` variant and therefore to a Soroban contract
 * error code that may appear in failed transaction result envelopes.
 *
 * # Numeric Ranges
 *
 * | Range    | Category   | Description                                   |
 * |----------|------------|-----------------------------------------------|
 * | 100–199  | Auth       | Authorization / authentication failures       |
 * | 200–299  | Balance    | Insufficient funds, bad amounts, overflows    |
 * | 300–399  | Math       | Arithmetic overflow/underflow, division by 0  |
 * | 400–499  | Validation | Input validation, state precondition failures |
 * | 500–599  | Upgrade    | Contract upgrade / WASM hash validation       |
 * | 600–699  | Event      | Event emission / schema violations            |
 *
 * # Usage
 *
 * ```typescript
 * import { ERROR_CODES, getErrorMessage, getErrorCategory } from "./sdk/errors";
 *
 * // Look up a code returned from a failed contract invocation:
 * const code = 200; // e.g. from ScErrorCode
 * console.log(getErrorMessage(code));   // "insufficient balance"
 * console.log(getErrorCategory(code));  // "Balance"
 *
 * // Check if a code belongs to the auth range:
 * console.log(isAuthError(code));  // false
 * ```
 */

// ---------------------------------------------------------------------------
// Error category type
// ---------------------------------------------------------------------------

/** The high-level category of a contract error code. */
export type ErrorCategory =
  | "Auth"
  | "Balance"
  | "Math"
  | "Validation"
  | "Upgrade"
  | "Event"
  | "Unknown";

// ---------------------------------------------------------------------------
// Error descriptor type
// ---------------------------------------------------------------------------

/** A single entry in the error code registry. */
export interface ErrorDescriptor {
  /** The numeric discriminant embedded in the contract ABI. */
  code: number;
  /** The Rust variant name (PascalCase). */
  name: string;
  /** Human-readable description suitable for end-user display. */
  message: string;
  /** High-level category for grouping / filtering. */
  category: ErrorCategory;
}

// ---------------------------------------------------------------------------
// Auth errors (100–199)
// ---------------------------------------------------------------------------

const AUTH_ERRORS: readonly ErrorDescriptor[] = [
  {
    code: 100,
    name: "Unauthorized",
    message: "unauthorized",
    category: "Auth",
  },
  {
    code: 101,
    name: "NotInitialized",
    message: "contract not initialized",
    category: "Auth",
  },
  {
    code: 102,
    name: "AlreadyInitialized",
    message: "contract already initialized",
    category: "Auth",
  },
  {
    code: 103,
    name: "NotAdmin",
    message: "caller is not admin",
    category: "Auth",
  },
  {
    code: 104,
    name: "NotOwner",
    message: "caller is not owner",
    category: "Auth",
  },
  {
    code: 105,
    name: "NotArbiter",
    message: "caller is not arbiter",
    category: "Auth",
  },
  {
    code: 106,
    name: "SignatureExpired",
    message: "signature expired",
    category: "Auth",
  },
  {
    code: 107,
    name: "InvalidSignature",
    message: "invalid signature",
    category: "Auth",
  },
  {
    code: 108,
    name: "RateLimitExceeded",
    message: "rate limit exceeded",
    category: "Auth",
  },
  {
    code: 109,
    name: "Reentrancy",
    message: "reentrancy detected",
    category: "Auth",
  },
] as const;

// ---------------------------------------------------------------------------
// Balance errors (200–299)
// ---------------------------------------------------------------------------

const BALANCE_ERRORS: readonly ErrorDescriptor[] = [
  {
    code: 200,
    name: "InsufficientBalance",
    message: "insufficient balance",
    category: "Balance",
  },
  {
    code: 201,
    name: "InsufficientAllowance",
    message: "insufficient allowance",
    category: "Balance",
  },
  {
    code: 202,
    name: "InsufficientReserves",
    message: "insufficient reserves",
    category: "Balance",
  },
  {
    code: 203,
    name: "ZeroAmount",
    message: "amount must be greater than zero",
    category: "Balance",
  },
  {
    code: 204,
    name: "AmountTooLarge",
    message: "amount exceeds maximum",
    category: "Balance",
  },
  {
    code: 205,
    name: "AmountTooSmall",
    message: "amount below minimum",
    category: "Balance",
  },
  {
    code: 206,
    name: "FeeTooHigh",
    message: "fee basis points exceed maximum",
    category: "Balance",
  },
  {
    code: 207,
    name: "TransferFailed",
    message: "token transfer failed",
    category: "Balance",
  },
  {
    code: 208,
    name: "TokenListMismatch",
    message: "token list length mismatch",
    category: "Balance",
  },
  {
    code: 209,
    name: "EmptyTokenList",
    message: "token list must not be empty",
    category: "Balance",
  },
] as const;

// ---------------------------------------------------------------------------
// Math errors (300–399)
// ---------------------------------------------------------------------------

const MATH_ERRORS: readonly ErrorDescriptor[] = [
  {
    code: 300,
    name: "Overflow",
    message: "arithmetic overflow",
    category: "Math",
  },
  {
    code: 301,
    name: "Underflow",
    message: "arithmetic underflow",
    category: "Math",
  },
  {
    code: 302,
    name: "DivisionByZero",
    message: "division by zero",
    category: "Math",
  },
  {
    code: 303,
    name: "NegativeValue",
    message: "negative value not allowed",
    category: "Math",
  },
  {
    code: 304,
    name: "CastTruncation",
    message: "integer cast would truncate",
    category: "Math",
  },
  {
    code: 305,
    name: "InvalidScale",
    message: "invalid scale factor",
    category: "Math",
  },
  {
    code: 306,
    name: "NotANumber",
    message: "result is not a number",
    category: "Math",
  },
] as const;

// ---------------------------------------------------------------------------
// Validation errors (400–499)
// ---------------------------------------------------------------------------

const VALIDATION_ERRORS: readonly ErrorDescriptor[] = [
  {
    code: 400,
    name: "InvalidInput",
    message: "invalid input",
    category: "Validation",
  },
  {
    code: 401,
    name: "InvalidDeadline",
    message: "invalid deadline",
    category: "Validation",
  },
  {
    code: 402,
    name: "DeadlinePassed",
    message: "deadline has passed",
    category: "Validation",
  },
  {
    code: 403,
    name: "DeadlineNotReached",
    message: "deadline not reached",
    category: "Validation",
  },
  {
    code: 404,
    name: "InvalidState",
    message: "invalid contract state",
    category: "Validation",
  },
  {
    code: 405,
    name: "InvalidParties",
    message: "invalid party addresses",
    category: "Validation",
  },
  {
    code: 406,
    name: "NotFound",
    message: "item not found",
    category: "Validation",
  },
  {
    code: 407,
    name: "Paused",
    message: "contract is paused",
    category: "Validation",
  },
  {
    code: 408,
    name: "NotPaused",
    message: "contract is not paused",
    category: "Validation",
  },
  {
    code: 409,
    name: "IndexOutOfRange",
    message: "index out of range",
    category: "Validation",
  },
  {
    code: 410,
    name: "InvalidThreshold",
    message: "invalid threshold",
    category: "Validation",
  },
  {
    code: 411,
    name: "StillLocked",
    message: "lock period has not elapsed",
    category: "Validation",
  },
  {
    code: 412,
    name: "BatchTooLarge",
    message: "batch size exceeds maximum",
    category: "Validation",
  },
] as const;

// ---------------------------------------------------------------------------
// Upgrade errors (500–599)
// ---------------------------------------------------------------------------

const UPGRADE_ERRORS: readonly ErrorDescriptor[] = [
  {
    code: 500,
    name: "EmptyWasmHash",
    message: "wasm hash must not be empty",
    category: "Upgrade",
  },
  {
    code: 501,
    name: "InterfaceMismatch",
    message: "wasm hash does not match required interface",
    category: "Upgrade",
  },
  {
    code: 502,
    name: "TimelockNotElapsed",
    message: "upgrade timelock has not elapsed",
    category: "Upgrade",
  },
  {
    code: 503,
    name: "NoPendingUpgrade",
    message: "no pending upgrade",
    category: "Upgrade",
  },
  {
    code: 504,
    name: "SameVersion",
    message: "new wasm hash is identical to current version",
    category: "Upgrade",
  },
  {
    code: 505,
    name: "MalformedWasm",
    message: "wasm bytecode is malformed or corrupted",
    category: "Upgrade",
  },
  {
    code: 506,
    name: "GovernanceRejected",
    message: "upgrade rejected by governance",
    category: "Upgrade",
  },
  {
    code: 507,
    name: "InsufficientApprovals",
    message: "insufficient approvals for upgrade",
    category: "Upgrade",
  },
] as const;

// ---------------------------------------------------------------------------
// Event errors (600–699)
// ---------------------------------------------------------------------------

const EVENT_ERRORS: readonly ErrorDescriptor[] = [
  {
    code: 600,
    name: "InvalidTopicCount",
    message: "invalid event topic count",
    category: "Event",
  },
  {
    code: 601,
    name: "MissingTopic",
    message: "required event topic is missing",
    category: "Event",
  },
  {
    code: 602,
    name: "UnknownEventType",
    message: "unknown event type",
    category: "Event",
  },
  {
    code: 603,
    name: "PayloadSchemaMismatch",
    message: "event payload does not match schema",
    category: "Event",
  },
] as const;

// ---------------------------------------------------------------------------
// Combined registry
// ---------------------------------------------------------------------------

/** Flat array of all known error descriptors, sorted by code. */
export const ERROR_CODES: readonly ErrorDescriptor[] = [
  ...AUTH_ERRORS,
  ...BALANCE_ERRORS,
  ...MATH_ERRORS,
  ...VALIDATION_ERRORS,
  ...UPGRADE_ERRORS,
  ...EVENT_ERRORS,
];

/** Map from numeric code to descriptor for O(1) lookup. */
export const ERROR_CODE_MAP: ReadonlyMap<number, ErrorDescriptor> = new Map(
  ERROR_CODES.map((e) => [e.code, e])
);

// ---------------------------------------------------------------------------
// Lookup helpers
// ---------------------------------------------------------------------------

/**
 * Returns the human-readable message for an error code, or a fallback string
 * if the code is not in the registry.
 *
 * @example
 * getErrorMessage(200)  // "insufficient balance"
 * getErrorMessage(9999) // "Unknown error code 9999"
 */
export function getErrorMessage(code: number): string {
  return ERROR_CODE_MAP.get(code)?.message ?? `Unknown error code ${code}`;
}

/**
 * Returns the Rust variant name for an error code, or `"Unknown"` if not found.
 *
 * @example
 * getErrorName(300)  // "Overflow"
 * getErrorName(9999) // "Unknown"
 */
export function getErrorName(code: number): string {
  return ERROR_CODE_MAP.get(code)?.name ?? "Unknown";
}

/**
 * Returns the high-level category for an error code.
 *
 * @example
 * getErrorCategory(100) // "Auth"
 * getErrorCategory(200) // "Balance"
 * getErrorCategory(999) // "Unknown"
 */
export function getErrorCategory(code: number): ErrorCategory {
  return ERROR_CODE_MAP.get(code)?.category ?? "Unknown";
}

/**
 * Returns the full descriptor for an error code, or `undefined` if not found.
 */
export function getErrorDescriptor(code: number): ErrorDescriptor | undefined {
  return ERROR_CODE_MAP.get(code);
}

// ---------------------------------------------------------------------------
// Category predicates
// ---------------------------------------------------------------------------

/** Returns `true` if `code` is in the Auth range (100–199). */
export function isAuthError(code: number): boolean {
  return code >= 100 && code <= 199;
}

/** Returns `true` if `code` is in the Balance range (200–299). */
export function isBalanceError(code: number): boolean {
  return code >= 200 && code <= 299;
}

/** Returns `true` if `code` is in the Math range (300–399). */
export function isMathError(code: number): boolean {
  return code >= 300 && code <= 399;
}

/** Returns `true` if `code` is in the Validation range (400–499). */
export function isValidationError(code: number): boolean {
  return code >= 400 && code <= 499;
}

/** Returns `true` if `code` is in the Upgrade range (500–599). */
export function isUpgradeError(code: number): boolean {
  return code >= 500 && code <= 599;
}

/** Returns `true` if `code` is in the Event range (600–699). */
export function isEventError(code: number): boolean {
  return code >= 600 && code <= 699;
}

/** Returns all descriptors for a given category. */
export function getErrorsByCategory(
  category: ErrorCategory
): readonly ErrorDescriptor[] {
  if (category === "Unknown") return [];
  return ERROR_CODES.filter((e) => e.category === category);
}

// ---------------------------------------------------------------------------
// Discriminant uniqueness check (lint) — runs at module load time in dev/test
// ---------------------------------------------------------------------------

/**
 * Verifies that all error codes in `ERROR_CODES` are unique and within their
 * declared ranges.  Throws if any invariant is violated.
 *
 * This runs automatically when the module is imported in a Node.js environment
 * with `NODE_ENV=test` or when called explicitly.  Production builds strip the
 * check via tree-shaking.
 */
export function assertErrorCodeInvariants(): void {
  const seen = new Set<number>();
  for (const { code, name, category } of ERROR_CODES) {
    if (seen.has(code)) {
      throw new Error(`Duplicate error code ${code} (variant "${name}")`);
    }
    seen.add(code);

    const inRange =
      (category === "Auth" && code >= 100 && code <= 199) ||
      (category === "Balance" && code >= 200 && code <= 299) ||
      (category === "Math" && code >= 300 && code <= 399) ||
      (category === "Validation" && code >= 400 && code <= 499) ||
      (category === "Upgrade" && code >= 500 && code <= 599) ||
      (category === "Event" && code >= 600 && code <= 699);

    if (!inRange) {
      throw new Error(
        `Error code ${code} ("${name}") is outside the declared range for category "${category}"`
      );
    }
  }
}

// Run the assertion automatically in test/development environments.
if (
  typeof process !== "undefined" &&
  (process.env["NODE_ENV"] === "test" ||
    process.env["NODE_ENV"] === "development")
) {
  assertErrorCodeInvariants();
}
