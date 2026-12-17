#!/usr/bin/env bash
# check-error-codes.sh
# ---------------------------------------------------------------------------
# Lint: verify that error enum discriminants in contracts/common/src/errors.rs
# are unique within each enum and fall within their declared numeric ranges.
#
# This script does NOT require `cargo test` to run.  It parses the Rust source
# directly with awk.
#
# Exit codes:
#   0 — all checks pass
#   1 — duplicate discriminants or out-of-range codes detected
# ---------------------------------------------------------------------------
set -euo pipefail

ERRORS_FILE="$(cd "$(dirname "$0")/.." && pwd)/contracts/common/src/errors.rs"

if [[ ! -f "$ERRORS_FILE" ]]; then
  echo "ERROR: Cannot find $ERRORS_FILE" >&2
  exit 1
fi

echo "Checking error code uniqueness and range compliance in:"
echo "  $ERRORS_FILE"
echo ""

FAIL=0

# ---------------------------------------------------------------------------
# Parse each enum block independently using awk.
# For each `pub enum FooError { ... }` block, extract (name, code) pairs and
# verify uniqueness within that enum.
# ---------------------------------------------------------------------------
ENUM_PAIRS=$(awk '
  /^pub enum [A-Za-z]+Error/ {
    in_enum = 1
    enum_name = $3
    next
  }
  in_enum && /^\}/ {
    in_enum = 0
    next
  }
  in_enum && /^\s*\/\// { next }
  in_enum && /[A-Za-z][A-Za-z0-9]+ = [0-9]+/ {
    # Skip if this line starts with // (doc comment inside enum)
    if ($0 ~ /^[[:space:]]*\/\//) next
    # Extract variant name and code using split
    for (i = 1; i <= NF; i++) {
      if ($i ~ /^[A-Za-z][A-Za-z0-9]+$/ && $(i+1) == "=" && $(i+2) ~ /^[0-9]+,?$/) {
        code = $(i+2)
        gsub(/,/, "", code)
        print enum_name " " code " " $i
        break
      }
    }
  }
' "$ERRORS_FILE")

if [[ -z "$ENUM_PAIRS" ]]; then
  echo "WARNING: No error code pairs found — is the file empty?" >&2
  exit 1
fi

# ---------------------------------------------------------------------------
# 1. Check uniqueness *within each enum*
# ---------------------------------------------------------------------------
CURRENT_ENUM=""
declare -A SEEN_CODES

while IFS=' ' read -r ENUM CODE NAME; do
  if [[ "$ENUM" != "$CURRENT_ENUM" ]]; then
    # New enum: reset seen map.
    unset SEEN_CODES
    declare -A SEEN_CODES
    CURRENT_ENUM="$ENUM"
  fi

  if [[ -n "${SEEN_CODES[$CODE]+x}" ]]; then
    echo "FAIL [$ENUM]: Duplicate discriminant $CODE — used by both '${SEEN_CODES[$CODE]}' and '$NAME'"
    FAIL=1
  else
    SEEN_CODES[$CODE]="$NAME"
  fi
done <<< "$ENUM_PAIRS"

if (( FAIL == 0 )); then
  echo "OK: All discriminants are unique within each enum."
fi

# ---------------------------------------------------------------------------
# 2. For CommonError specifically: verify range compliance
#    (the combined enum must follow the declared partitioning)
# ---------------------------------------------------------------------------
COMMON_PAIRS=$(echo "$ENUM_PAIRS" | awk '$1 == "CommonError" {print $2, $3}')

if [[ -z "$COMMON_PAIRS" ]]; then
  echo "WARNING: CommonError enum not found in $ERRORS_FILE" >&2
else
  OUT_OF_RANGE=""
  while IFS=' ' read -r CODE NAME; do
    IN_RANGE=0
    if (( CODE >= 100 && CODE <= 199 )); then IN_RANGE=1; fi
    if (( CODE >= 200 && CODE <= 299 )); then IN_RANGE=1; fi
    if (( CODE >= 300 && CODE <= 399 )); then IN_RANGE=1; fi
    if (( CODE >= 400 && CODE <= 499 )); then IN_RANGE=1; fi
    if (( CODE >= 500 && CODE <= 599 )); then IN_RANGE=1; fi
    if (( CODE >= 600 && CODE <= 699 )); then IN_RANGE=1; fi

    if (( IN_RANGE == 0 )); then
      OUT_OF_RANGE="$OUT_OF_RANGE\n  Code $CODE ($NAME) is outside all declared ranges"
      FAIL=1
    fi
  done <<< "$COMMON_PAIRS"

  if [[ -n "$OUT_OF_RANGE" ]]; then
    echo "FAIL [CommonError]: Out-of-range discriminants detected:"
    printf "%b\n" "$OUT_OF_RANGE"
  else
    echo "OK: All CommonError discriminants are within declared ranges."
  fi
fi

# ---------------------------------------------------------------------------
# 3. Verify per-category enums stay within their own range
# ---------------------------------------------------------------------------
declare -A CATEGORY_RANGES
CATEGORY_RANGES["AuthError"]="100 199"
CATEGORY_RANGES["BalanceError"]="200 299"
CATEGORY_RANGES["MathError"]="300 399"
CATEGORY_RANGES["ValidationError"]="400 499"
CATEGORY_RANGES["UpgradeError"]="500 599"
CATEGORY_RANGES["EventError"]="600 699"

for ENUM in "${!CATEGORY_RANGES[@]}"; do
  RANGE="${CATEGORY_RANGES[$ENUM]}"
  LOW=$(echo "$RANGE" | cut -d' ' -f1)
  HIGH=$(echo "$RANGE" | cut -d' ' -f2)

  ENUM_SPECIFIC=$(echo "$ENUM_PAIRS" | awk -v e="$ENUM" '$1 == e {print $2, $3}')
  if [[ -z "$ENUM_SPECIFIC" ]]; then
    continue
  fi

  while IFS=' ' read -r CODE NAME; do
    if (( CODE < LOW || CODE > HIGH )); then
      echo "FAIL [$ENUM]: Code $CODE ('$NAME') is outside range ${LOW}–${HIGH}"
      FAIL=1
    fi
  done <<< "$ENUM_SPECIFIC"
done

echo ""
if (( FAIL == 1 )); then
  echo "RESULT: Error code lint FAILED."
  exit 1
else
  echo "RESULT: Error code lint PASSED."
  exit 0
fi
