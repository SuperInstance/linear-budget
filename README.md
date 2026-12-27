# linear-budget

**Budget-typed APIs.** Move-only linear budget tokens for tokens,
money, time and privacy-ε: double-spending and cloning are compile
errors, conservation is exact integer arithmetic, and every spend
leaves a receipt.

```toml
[dependencies]
linear-budget = "0.1"
```

## Why this exists

Rate limiters (`governor`, 106M downloads) answer "how fast".
Nothing maintained in Rust answers "how much in total, across
resources, with conservation, enforced by types" — the 2026-12-27
SuperInstance scouting report (`synergy-brainstorming/SCOUTING.md`)
found `budget-context` at 68 downloads, `typestate` dead since 2021,
and DP budget runtimes dead since 2022. Meanwhile every agent fleet
hand-rolls token/dollar caps in integers and discovers leaks in the
invoice.

Rust ownership is already a linear type system; this crate just
refuses to give the linearity away. `Budget<R>` has no `Clone` and
no `Copy`. That absence is the feature:

```compile_fail
use linear_budget::{Budget, Tokens};
let b = Budget::<Tokens>::mint(100);
let (receipt, _rest) = b.spend(60).unwrap();
let _again = b.spend(60); // use of moved value: double-spend, caught
```

## Quick start

```rust
use linear_budget::{Budget, Ledger, Tokens};

let root = Budget::<Tokens>::mint(1_000_000);
let (for_agents, reserve) = root.split(750_000).unwrap();
let (a, b) = for_agents.split(400_000).unwrap();

let mut ledger = Ledger::<Tokens>::new(1_000_000);
let (r1, a_left) = a.spend(123_456).unwrap();
ledger.record(r1);
let (r2, _b_left) = b.spend_all();
ledger.record(r2);
let reserve = reserve.merge(a_left).unwrap();
assert!(ledger.check_conservation(&[&reserve]));
```

## Design

- **Exact minor units.** Tokens, cents, milliseconds, micro-ε.
  Conservation is equality, not float tolerance:
  `Σ receipts + Σ live budgets = minted root`, property-tested over
  random split/spend/merge trees.
- **Refusal is lossless.** A failed `spend`/`split` returns the
  budget untouched inside the error. Refusing must not destroy the
  allowance.
- **`mint` is the only source**, named to be greppable: audit the
  mint sites and you have audited creation.
- **Leaks are detectable.** Dropping a budget is allowed by the
  language; it breaks the ledger equality, which is the point of
  keeping books.
- **`Bundle` spends atomically** across tokens + money + time + ε:
  an API call costs all four at once, and partial charging is how
  budgets silently leak.
- **`PrivacyLedger`** is sequential composition as a type: ε adds
  per query, and when the total is spent, queries are refused.
- Custom resources via the `Resource` trait; budgets of different
  resources cannot merge (different types).

## Honest limitations

- Linearity is per-process. Across machines, pair with
  `escrow-crdt` (rights conserved under partition) — this crate
  types the local half of that law.
- `mint` can be called anywhere; the type system makes creation
  visible, not impossible. Treat mint sites like `unsafe` sites in
  review.
- No expiry/refill policies (that is `governor`'s job, and it does
  it well); this crate is totals and conservation.
- Amounts are `u64` minor units; overflow is checked and refused.

## Not this? Look next

- Across machines / under partition? Use [escrow-crdt](https://github.com/SuperInstance/escrow-crdt); linearity here is per-process. This crate types the local half of the conservation law.
- Need rate limiting / expiry / refill policies? That is a governor's job; this crate is totals and conservation, amounts `u64` minor units, overflow checked and refused.
- `mint` can be called anywhere — creation is visible, not impossible; treat mint sites like `unsafe` in review. Need audit of a conserved total over time? [conservation-core](https://github.com/SuperInstance/conservation-core).

## Goes with

Recipe: `Budget<R>` tokens (Tokens/Money/Time/PrivacyEpsilon) → spend leaves `Receipt<R>` → receipts feed [proof-carrying-generation](https://github.com/SuperInstance/proof-carrying-generation) traces as grounded metrics, and rights distribution to [escrow-crdt](https://github.com/SuperInstance/escrow-crdt) for replicas. Double-spend/clone are compile errors, not runtime checks.

## Help improve / expand

- Expiry/refill as explicit policy types (not hidden in Budget): state conservation equation with refill terms.
- Serde/wire form for Receipt with replay protection: a replayed receipt must be refused in tests.
- A program that double-spends and compiles falsifies the core claim — submit it.

## Where this fits

The in-process member of the conservation family: `escrow-crdt`
keeps the same law across partitioned replicas,
`proof-carrying-generation` certifies that generated plans stayed
in budget, `mixing-certificates`/`spectral-gap-cert` certify
dynamics and graphs, `manski-bounds` bounds identification. Budget
conservation is one law at three scales: type, process, fleet.

Zero dependencies. MIT. `cargo run --example fleet_spend` splits a
fleet token budget and balances the books.
