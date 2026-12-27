//! Budget-typed APIs: linear budget tokens that cannot be
//! double-spent, cloned, or leaked — checked by the compiler.
//!
//! Rate limiters (`governor`, 106M downloads) answer "how fast".
//! Nothing in Rust answers "how much, in total, across tokens /
//! dollars / seconds / privacy-ε, with conservation" as a *type*.
//! The scouting report (SuperInstance, 2026-12-27) found
//! `budget-context` at 68 downloads and `typestate` dead since 2021.
//!
//! The idea is linear typing, which Rust's ownership already
//! enforces if you let it: a [`Budget<R>`] is move-only (no
//! `Clone`, no `Copy`). Spending consumes it and returns the
//! remainder plus a [`Receipt`]; splitting consumes it and returns
//! two budgets summing to the original; merging is the only way
//! back. There is no operation that creates budget from nothing
//! except the explicitly named [`Budget::mint`], which is where
//! audits belong. Double-spending is a use-after-move compile
//! error:
//!
//! ```compile_fail
//! use linear_budget::{Budget, Tokens};
//! let b = Budget::<Tokens>::mint(100);
//! let (receipt, _rest) = b.spend(60).unwrap();
//! let _again = b.spend(60); // ERROR: use of moved value
//! ```
//!
//! ```compile_fail
//! use linear_budget::{Budget, Tokens};
//! let b = Budget::<Tokens>::mint(100);
//! let c = b.clone(); // ERROR: Budget is not Clone — that is the point
//! ```
//!
//! Amounts are exact integer minor units (tokens, cents,
//! milliseconds, micro-ε), so conservation is arithmetic equality,
//! not floating-point hope: `Σ receipts + Σ live budgets = minted`.
//!
//! # Example
//!
//! ```
//! use linear_budget::{Budget, Ledger, Tokens};
//!
//! let root = Budget::<Tokens>::mint(1_000_000);
//! let (for_agents, mut reserve) = root.split(750_000).unwrap();
//! let (a, b) = for_agents.split(400_000).unwrap();
//!
//! let mut ledger = Ledger::<Tokens>::new(1_000_000);
//! let (r1, a_left) = a.spend(123_456).unwrap();
//! ledger.record(r1);
//! let (r2, _b_left) = b.spend_all();
//! ledger.record(r2);
//! reserve = reserve.merge(a_left).unwrap();
//! assert!(ledger.check_conservation(&[&reserve]));
//! ```
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

use std::fmt;
use std::marker::PhantomData;

/// A resource that budgets can be denominated in. Implement for
/// your own resource; the built-ins cover the common four.
pub trait Resource: Sized {
    /// Human-readable name, used in receipts and errors.
    const NAME: &'static str;
    /// What one minor unit means (documentation value).
    const UNIT: &'static str;
}

/// LLM / API tokens. Minor unit = 1 token.
#[derive(Debug)]
pub struct Tokens;
impl Resource for Tokens {
    const NAME: &'static str = "tokens";
    const UNIT: &'static str = "token";
}

/// Money. Minor unit = 1 cent (use your currency's minor unit;
/// the type does not convert currencies — one budget, one currency).
#[derive(Debug)]
pub struct Money;
impl Resource for Money {
    const NAME: &'static str = "money";
    const UNIT: &'static str = "cent";
}

/// Wall-clock time. Minor unit = 1 millisecond.
#[derive(Debug)]
pub struct Time;
impl Resource for Time {
    const NAME: &'static str = "time";
    const UNIT: &'static str = "millisecond";
}

/// Differential-privacy epsilon. Minor unit = 1 micro-ε
/// (ε = 1.0 is `1_000_000`). Sequential composition is addition,
/// which is exactly budget spending; see [`PrivacyLedger`].
#[derive(Debug)]
pub struct PrivacyEpsilon;
impl Resource for PrivacyEpsilon {
    const NAME: &'static str = "privacy-epsilon";
    const UNIT: &'static str = "micro-epsilon";
}

/// Why a budget operation was refused. Note what is *not* here:
/// double-spend and cloning are compile errors, not runtime ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetError {
    Insufficient { held: u64, requested: u64 },
    ZeroAmount,
    Overflow,
}

impl fmt::Display for BudgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BudgetError::Insufficient { held, requested } => {
                write!(f, "insufficient budget: held {held}, requested {requested}")
            }
            BudgetError::ZeroAmount => write!(f, "amount must be positive"),
            BudgetError::Overflow => write!(f, "arithmetic overflow"),
        }
    }
}
impl std::error::Error for BudgetError {}

/// Proof that `amount` of resource `R` was spent from a budget.
/// Receipts are how spending is accounted after the fact; a
/// [`Ledger`] sums them against the minted root.
#[derive(Clone, PartialEq, Eq)]
pub struct Receipt<R: Resource> {
    amount: u64,
    marker: PhantomData<R>,
}

impl<R: Resource> fmt::Debug for Receipt<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Receipt<{}>({})", R::NAME, self.amount)
    }
}

impl<R: Resource> Receipt<R> {
    pub fn amount(&self) -> u64 {
        self.amount
    }
}

/// A move-only budget of resource `R`. The linearity is the API:
///
/// * `spend` consumes and returns `(Receipt, remainder)`;
/// * `split` consumes and returns two budgets summing to the whole;
/// * `merge` is the only recombination;
/// * dropping a budget destroys that allowance (a leak the type
///   system permits but [`Ledger::check_conservation`] detects,
///   because the books stop balancing).
#[derive(PartialEq, Eq)]
pub struct Budget<R: Resource> {
    amount: u64,
    marker: PhantomData<R>,
}

// Deliberately no Clone/Copy. That absence is the feature.

impl<R: Resource> fmt::Debug for Budget<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Budget<{}>({})", R::NAME, self.amount)
    }
}

impl<R: Resource> Budget<R> {
    /// Create budget from nothing. This is the *only* source;
    /// call it at exactly the places an auditor should look
    /// (config load, billing period start, ε allocation).
    pub fn mint(amount: u64) -> Budget<R> {
        Budget {
            amount,
            marker: PhantomData,
        }
    }

    /// An empty budget (identity for `merge`).
    pub fn zero() -> Budget<R> {
        Budget::mint(0)
    }

    pub fn amount(&self) -> u64 {
        self.amount
    }
    pub fn is_zero(&self) -> bool {
        self.amount == 0
    }

    /// Spend `amount`: returns the receipt and the remaining
    /// budget. On insufficiency the budget is returned untouched
    /// inside the error path via `Err((error, self))` — refusing
    /// must not destroy the allowance.
    pub fn spend(self, amount: u64) -> Result<(Receipt<R>, Budget<R>), (BudgetError, Budget<R>)> {
        if amount == 0 {
            return Err((BudgetError::ZeroAmount, self));
        }
        if amount > self.amount {
            return Err((
                BudgetError::Insufficient {
                    held: self.amount,
                    requested: amount,
                },
                self,
            ));
        }
        Ok((
            Receipt {
                amount,
                marker: PhantomData,
            },
            Budget::mint(self.amount - amount),
        ))
    }

    /// Spend everything: receipt for the full amount, no remainder.
    pub fn spend_all(self) -> (Receipt<R>, Budget<R>) {
        (
            Receipt {
                amount: self.amount,
                marker: PhantomData,
            },
            Budget::zero(),
        )
    }

    /// Split into `(amount, rest)`. Conservation is exact:
    /// the two parts sum to the original.
    pub fn split(self, amount: u64) -> Result<(Budget<R>, Budget<R>), (BudgetError, Budget<R>)> {
        if amount > self.amount {
            return Err((
                BudgetError::Insufficient {
                    held: self.amount,
                    requested: amount,
                },
                self,
            ));
        }
        Ok((Budget::mint(amount), Budget::mint(self.amount - amount)))
    }

    /// Split into `n` parts as equal as possible (remainder goes
    /// one unit each to the first parts). Sum is exact.
    pub fn split_evenly(self, n: usize) -> Vec<Budget<R>> {
        assert!(n > 0, "split_evenly needs n >= 1");
        let base = self.amount / n as u64;
        let extra = (self.amount % n as u64) as usize;
        (0..n)
            .map(|i| Budget::mint(base + if i < extra { 1 } else { 0 }))
            .collect()
    }

    /// Merge two budgets of the same resource.
    pub fn merge(self, other: Budget<R>) -> Result<Budget<R>, BudgetError> {
        self.amount
            .checked_add(other.amount)
            .map(Budget::mint)
            .ok_or(BudgetError::Overflow)
    }
}

impl<R: Resource> fmt::Display for Budget<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} ({})", self.amount, R::UNIT, R::NAME)
    }
}

/// Accounting for one minted root: record receipts, then check
/// that receipts + live budgets still sum to the root. A dropped
/// (leaked) budget breaks the equality and is caught here.
#[derive(Debug, Clone)]
pub struct Ledger<R: Resource> {
    root: u64,
    spent: u64,
    receipts: usize,
    marker: PhantomData<R>,
}

impl<R: Resource> Ledger<R> {
    pub fn new(root_amount: u64) -> Ledger<R> {
        Ledger {
            root: root_amount,
            spent: 0,
            receipts: 0,
            marker: PhantomData,
        }
    }
    pub fn record(&mut self, receipt: Receipt<R>) {
        self.spent += receipt.amount;
        self.receipts += 1;
    }
    pub fn total_spent(&self) -> u64 {
        self.spent
    }
    pub fn receipt_count(&self) -> usize {
        self.receipts
    }
    /// `spent + Σ live == root`?
    pub fn check_conservation(&self, live: &[&Budget<R>]) -> bool {
        let live_sum: u128 = live.iter().map(|b| b.amount() as u128).sum();
        self.spent as u128 + live_sum == self.root as u128
    }
}

/// A multi-resource bundle: tokens + money + time + privacy-ε,
/// spent atomically (all-or-nothing). Real API calls cost all
/// four at once; partial spends are how budgets silently leak.
#[derive(Debug)]
pub struct Bundle {
    pub tokens: Budget<Tokens>,
    pub money: Budget<Money>,
    pub time: Budget<Time>,
    pub epsilon: Budget<PrivacyEpsilon>,
}

/// Cost of one operation in all four resources (minor units).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cost {
    pub tokens: u64,
    pub money_cents: u64,
    pub time_ms: u64,
    pub epsilon_micro: u64,
}

impl Bundle {
    pub fn new(tokens: u64, money_cents: u64, time_ms: u64, epsilon_micro: u64) -> Bundle {
        Bundle {
            tokens: Budget::mint(tokens),
            money: Budget::mint(money_cents),
            time: Budget::mint(time_ms),
            epsilon: Budget::mint(epsilon_micro),
        }
    }

    /// Can this bundle afford `cost` in every resource?
    pub fn can_afford(&self, cost: &Cost) -> bool {
        self.tokens.amount() >= cost.tokens
            && self.money.amount() >= cost.money_cents
            && self.time.amount() >= cost.time_ms
            && self.epsilon.amount() >= cost.epsilon_micro
    }

    /// Spend `cost` atomically. Either every resource is charged
    /// (receipts returned) or none is (bundle returned untouched).
    pub fn spend(self, cost: &Cost) -> Result<(BundleReceipts, Bundle), (BudgetError, Bundle)> {
        if !self.can_afford(cost) {
            // Report the first binding resource.
            let (held, requested) = if self.tokens.amount() < cost.tokens {
                (self.tokens.amount(), cost.tokens)
            } else if self.money.amount() < cost.money_cents {
                (self.money.amount(), cost.money_cents)
            } else if self.time.amount() < cost.time_ms {
                (self.time.amount(), cost.time_ms)
            } else {
                (self.epsilon.amount(), cost.epsilon_micro)
            };
            return Err((BudgetError::Insufficient { held, requested }, self));
        }
        fn charge<R: Resource>(b: Budget<R>, amt: u64) -> (Receipt<R>, Budget<R>) {
            if amt == 0 {
                (
                    Receipt {
                        amount: 0,
                        marker: PhantomData,
                    },
                    b,
                )
            } else {
                b.spend(amt).expect("affordability checked")
            }
        }
        let (rt, tokens) = charge(self.tokens, cost.tokens);
        let (rm, money) = charge(self.money, cost.money_cents);
        let (rti, time) = charge(self.time, cost.time_ms);
        let (re, epsilon) = charge(self.epsilon, cost.epsilon_micro);
        Ok((
            BundleReceipts {
                tokens: rt,
                money: rm,
                time: rti,
                epsilon: re,
            },
            Bundle {
                tokens,
                money,
                time,
                epsilon,
            },
        ))
    }
}

/// Receipts from an atomic bundle spend.
#[derive(Debug)]
pub struct BundleReceipts {
    pub tokens: Receipt<Tokens>,
    pub money: Receipt<Money>,
    pub time: Receipt<Time>,
    pub epsilon: Receipt<PrivacyEpsilon>,
}

/// Differential-privacy ε accounting: a total ε budget, spent per
/// query under sequential composition (ε adds). When it is gone,
/// queries are refused — the composition theorem as a type.
#[derive(Debug)]
pub struct PrivacyLedger {
    budget: Budget<PrivacyEpsilon>,
    total_micro: u64,
    queries: usize,
}

impl PrivacyLedger {
    /// Total privacy budget ε = `total_micro / 1_000_000`.
    pub fn new(total_micro: u64) -> PrivacyLedger {
        PrivacyLedger {
            budget: Budget::mint(total_micro),
            total_micro,
            queries: 0,
        }
    }
    pub fn remaining_micro(&self) -> u64 {
        self.budget.amount()
    }
    pub fn remaining_epsilon(&self) -> f64 {
        self.budget.amount() as f64 / 1_000_000.0
    }
    pub fn spent_epsilon(&self) -> f64 {
        (self.total_micro - self.budget.amount()) as f64 / 1_000_000.0
    }
    pub fn queries(&self) -> usize {
        self.queries
    }
    /// Charge one query at ε = `epsilon_micro / 1_000_000`.
    /// Refused (ledger untouched) if it would exceed the total.
    pub fn charge(&mut self, epsilon_micro: u64) -> Result<(), BudgetError> {
        // Take the budget out, spend, put the remainder back.
        let b = std::mem::replace(&mut self.budget, Budget::zero());
        match b.spend(epsilon_micro) {
            Ok((_receipt, rest)) => {
                self.budget = rest;
                self.queries += 1;
                Ok(())
            }
            Err((e, back)) => {
                self.budget = back;
                Err(e)
            }
        }
    }
}
