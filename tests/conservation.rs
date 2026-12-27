use linear_budget::{Budget, Bundle, Cost, Ledger, Money, PrivacyLedger, Tokens};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

#[test]
fn split_spend_merge_conserves_exactly() {
    let root = Budget::<Tokens>::mint(1_000);
    let (a, rest) = root.split(333).unwrap();
    let (b, c) = rest.split(333).unwrap();
    assert_eq!(a.amount() + b.amount() + c.amount(), 1_000);
    let mut ledger = Ledger::<Tokens>::new(1_000);
    let (r, a_left) = a.spend(100).unwrap();
    ledger.record(r);
    let merged = a_left.merge(b).unwrap().merge(c).unwrap();
    assert_eq!(merged.amount(), 900);
    assert!(ledger.check_conservation(&[&merged]));
}

#[test]
fn refusal_returns_budget_untouched() {
    let b = Budget::<Money>::mint(50);
    let (err, b) = b.spend(51).unwrap_err();
    assert_eq!(b.amount(), 50);
    assert!(format!("{err}").contains("insufficient"));
    let (_err, b) = b.split(100).unwrap_err();
    assert_eq!(b.amount(), 50);
}

#[test]
fn split_evenly_exact() {
    let parts = Budget::<Tokens>::mint(10).split_evenly(3);
    let amounts: Vec<u64> = parts.iter().map(|p| p.amount()).collect();
    assert_eq!(amounts, vec![4, 3, 3]);
    assert_eq!(amounts.iter().sum::<u64>(), 10);
}

#[test]
fn dropped_budget_breaks_books_detectably() {
    let root = Budget::<Tokens>::mint(100);
    let (a, b) = root.split(40).unwrap();
    let ledger = Ledger::<Tokens>::new(100);
    drop(a); // leaked allowance
    assert!(!ledger.check_conservation(&[&b]));
}

#[test]
fn bundle_spend_is_atomic() {
    let bundle = Bundle::new(1_000, 500, 60_000, 1_000_000);
    let cost = Cost {
        tokens: 100,
        money_cents: 501,
        time_ms: 1_000,
        epsilon_micro: 10_000,
    };
    // Money binds: nothing is charged.
    let (_err, bundle) = bundle.spend(&cost).unwrap_err();
    assert_eq!(bundle.tokens.amount(), 1_000);
    assert_eq!(bundle.money.amount(), 500);
    let ok = Cost {
        money_cents: 500,
        ..cost
    };
    let (receipts, bundle) = bundle.spend(&ok).unwrap();
    assert_eq!(receipts.tokens.amount(), 100);
    assert_eq!(bundle.tokens.amount(), 900);
    assert_eq!(bundle.money.amount(), 0);
}

#[test]
fn privacy_ledger_enforces_composition() {
    let mut dp = PrivacyLedger::new(1_000_000); // epsilon = 1.0 total
    for _ in 0..10 {
        dp.charge(100_000).unwrap(); // 0.1 per query
    }
    assert_eq!(dp.queries(), 10);
    assert_eq!(dp.remaining_micro(), 0);
    assert!(dp.charge(1).is_err()); // budget exhausted: refused
    assert!((dp.spent_epsilon() - 1.0).abs() < 1e-12);
}

/// Property test: random split/spend/merge tree over a root budget;
/// receipts + live budgets always sum to the root exactly.
#[test]
fn random_budget_tree_conserves() {
    for seed in 1..30u64 {
        let mut rng = Rng(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) | 1);
        let root_amt = 1_000_000u64;
        let mut live: Vec<Budget<Tokens>> = vec![Budget::mint(root_amt)];
        let mut ledger = Ledger::<Tokens>::new(root_amt);
        for _ in 0..500 {
            if live.is_empty() {
                break;
            }
            let i = (rng.next() % live.len() as u64) as usize;
            let b = live.swap_remove(i);
            match rng.next() % 3 {
                0 if b.amount() > 1 => {
                    let amt = 1 + rng.next() % b.amount();
                    let (x, y) = b.split(amt).unwrap();
                    live.push(x);
                    live.push(y);
                }
                1 if b.amount() > 0 => {
                    let amt = 1 + rng.next() % b.amount();
                    let (r, rest) = b.spend(amt).unwrap();
                    ledger.record(r);
                    live.push(rest);
                }
                _ => {
                    if let Some(other) = live.pop() {
                        live.push(b.merge(other).unwrap());
                    } else {
                        live.push(b);
                    }
                }
            }
            let refs: Vec<&Budget<Tokens>> = live.iter().collect();
            assert!(ledger.check_conservation(&refs), "seed {seed}");
        }
    }
}
