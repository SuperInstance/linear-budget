//! A fleet API budget, split between agents, spent with receipts.
//! Try double-spending in this file: it will not compile.
use linear_budget::{Budget, Bundle, Cost, Ledger, Tokens};

fn main() {
    // Monthly token root, split across three agents + reserve.
    let root = Budget::<Tokens>::mint(10_000_000);
    let (agents, reserve) = root.split(9_000_000).unwrap();
    let shares = agents.split_evenly(3);
    let mut ledger = Ledger::<Tokens>::new(10_000_000);
    let mut leftovers = Vec::new();
    for (i, share) in shares.into_iter().enumerate() {
        let spend = 1_000_000 + (i as u64) * 777_777;
        let (receipt, left) = share.spend(spend).unwrap();
        println!("agent {i}: spent {} tokens", receipt.amount());
        ledger.record(receipt);
        leftovers.push(left);
    }
    let mut live: Vec<&Budget<Tokens>> = leftovers.iter().collect();
    live.push(&reserve);
    println!("books balance: {}", ledger.check_conservation(&live));
    println!("total spent:   {}", ledger.total_spent());

    // One API call, four resources, atomic.
    let bundle = Bundle::new(100_000, 2_500, 300_000, 500_000);
    let call = Cost {
        tokens: 8_192,
        money_cents: 37,
        time_ms: 4_200,
        epsilon_micro: 0,
    };
    let (_receipts, bundle) = bundle.spend(&call).unwrap();
    println!(
        "after one call: {} tokens, {} cents, {} ms left",
        bundle.tokens.amount(),
        bundle.money.amount(),
        bundle.time.amount()
    );
}
