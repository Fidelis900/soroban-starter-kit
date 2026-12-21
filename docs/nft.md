# NFT Contract Documentation

This document describes the behavior of the NFT contract, including minting modes, soulbound (non-transferable) tokens, transfers, approvals, burning, and royalty reporting.

## Minting Modes

The contract supports several minting entry points:

### `mint`

Mints a single token to a recipient.

- Assigns the next sequential token ID.
- Enforces the collection supply cap (if configured).
- Applies the collection-level soulbound setting to the new token.
- Emits a mint event.

### `mint_with_soulbound`

Mints a single token with an explicit soulbound flag.

- Behaves like `mint`, but the caller specifies whether the token is soulbound.
- A token minted as soulbound is permanently non-transferable (see [Soulbound Rules](#soulbound-rules)).
- Enforces the collection supply cap (if configured).

### `mint_batch`

Mints multiple tokens in a single call.

- Accepts a list of recipients and mints one token per recipient.
- Enforces the collection supply cap across the entire batch; the call fails if the batch would exceed the cap.
- Each token inherits the collection-level soulbound setting.

### Supply Cap

- The collection may define a maximum total supply.
- Every mint path (`mint`, `mint_with_soulbound`, `mint_batch`) checks the cap before minting.
- If no cap is configured, minting is unbounded.

### Per-Token Royalty Overrides

- A token may carry a per-token royalty override set at mint time or via an admin call.
- Overrides take precedence over the collection default when computing royalties (see [Royalty Calculation](#royalty-calculation)).

## Soulbound Rules

Soulbound tokens are non-transferable. Soulbound status can be set at two levels:

- **Collection-level**: a collection-wide flag that makes all newly minted tokens soulbound.
- **Per-token**: an individual token flag set via `mint_with_soulbound` or an admin call.

Rules:

- Soulbound tokens **cannot** be transferred via `transfer`, `transfer_from`, or `transfer_batch`. Any such attempt fails.
- Soulbound tokens **can** be minted and **can** be burned by their owner (or an approved operator).
- Soulbound status is permanent once set; it cannot be cleared.
- Approvals on a soulbound token may still be granted, but they cannot be used to transfer the token.

## Transfers and Approvals

### Transfers

- `transfer` moves a token from the caller to a recipient.
- `transfer_from` moves a token on behalf of the owner, requiring the caller to be approved (single-token approval or operator approval).
- `transfer_batch` moves multiple tokens in one call; each token is validated individually (including soulbound checks).
- Transfers of soulbound tokens are rejected.

### Approvals

- **Single-token approvals**: `approve` grants an address permission to transfer a specific token. Single-token approvals are **cleared** whenever the token is transferred or burned.
- **Operator approvals**: `set_approval_for_all` grants an operator permission to transfer all of the owner's tokens. Operator approvals persist across transfers and burns until explicitly revoked.

## Burning

- `burn` destroys a token. The caller must be the token owner or an approved operator.
- Burning a soulbound token is allowed.
- Burning clears any single-token approval for that token.
- Emits a `Burn` event containing:
  - the token ID,
  - the previous owner,
  - the caller (the address that invoked the burn).

## URI Validation

- Token and collection URIs must be non-empty and well-formed.
- URI setters validate input and reject empty or malformed values.
- URI updates are restricted to authorized addresses (owner/admin).

## Royalty Calculation

Royalties follow an EIP-2981-style interface via `royalty_info(token_id, sale_price)`.

- Royalties are expressed in **basis points** (1 basis point = 0.01%; 10,000 basis points = 100%).
- The royalty rate is **capped at 15%** (1,500 basis points). Any configured rate above the cap is clamped to 15%.
- **Precedence**: a per-token royalty override takes precedence over the collection default. If no per-token override exists, the collection default is used.
- The royalty amount is computed as `sale_price * royalty_bps / 10_000`, **rounded down** to the nearest integer.
- `royalty_info` returns the royalty recipient and the computed royalty amount. If no royalty is configured, it returns a zero amount.