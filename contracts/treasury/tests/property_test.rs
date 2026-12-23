#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects
)]
#![cfg(test)]

extern crate std;

use proptest::prelude::*;
use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Ledger as _},
    token::{Client as TokenClient, StellarAssetClient},
    Address, Env, Vec,
};
use treasury::{TreasuryContract, TreasuryContractClient};

#[derive(Debug, Clone)]
enum Op {
    CreateStream {
        deposit: i128,
        rate: i128,
        start: u64,
        length: u64,
        cliff_pct: u64,
    },
    Advance(u64),
    Claim(usize),
    Cancel(usize),
    /// Governor spend; `use_stream_category` makes it share the STREAM limit.
    Spend {
        amount: i128,
        use_stream_category: bool,
    },
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (
            1i128..=50_000,
            1i128..=1_000,
            0u64..=500,
            1u64..=20_000,
            0u64..=100
        )
            .prop_map(
                |(deposit, rate, start, length, cliff_pct)| Op::CreateStream {
                    deposit,
                    rate,
                    start,
                    length,
                    cliff_pct,
                }
            ),
        (1u64..=5_000).prop_map(Op::Advance),
        (0usize..8).prop_map(Op::Claim),
        (0usize..8).prop_map(Op::Cancel),
        (1i128..=50_000, any::<bool>()).prop_map(|(amount, use_stream_category)| Op::Spend {
            amount,
            use_stream_category,
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn streams_and_category_limits_never_overspend(
        stream_limit in 0i128..=400_000,
        spend_limit in 0i128..=400_000,
        ops in prop::collection::vec(op(), 1..40),
    ) {
        run(stream_limit, spend_limit, ops);
    }
}

fn run(stream_limit: i128, spend_limit: i128, ops: std::vec::Vec<Op>) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);

    let token_admin = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(token_admin)
        .address();
    let contract_id = env.register(TreasuryContract, ());
    let client = TreasuryContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let mut signers = Vec::new(&env);
    signers.push_back(admin.clone());
    signers.push_back(Address::generate(&env));
    client.initialize(&admin, &signers, &2);

    let governor = Address::generate(&env);
    client.set_governor(&admin, &governor);

    let stream_category = symbol_short!("STREAM");
    let spend_category = symbol_short!("OPS");
    client.set_category_limit(&admin, &stream_category, &stream_limit);
    client.set_category_limit(&admin, &spend_category, &spend_limit);

    StellarAssetClient::new(&env, &token).mint(&contract_id, &1_000_000);
    let token_client = TokenClient::new(&env, &token);
    let recipient = Address::generate(&env);
    let spend_to = Address::generate(&env);

    let mut streams: std::vec::Vec<u64> = std::vec::Vec::new();

    for op in ops {
        match op {
            Op::CreateStream {
                deposit,
                rate,
                start,
                length,
                cliff_pct,
            } => {
                let start_time = env.ledger().timestamp() + start;
                let stop_time = start_time + length;
                let cliff = start_time + length * cliff_pct / 100;
                if let Ok(Ok(id)) = client.try_create_stream(
                    &admin,
                    &recipient,
                    &token,
                    &deposit,
                    &start_time,
                    &stop_time,
                    &rate,
                    &cliff,
                ) {
                    streams.push(id);
                }
            }
            Op::Advance(seconds) => {
                env.ledger()
                    .set_timestamp(env.ledger().timestamp() + seconds);
            }
            Op::Claim(index) => {
                if let Some(id) = streams.get(index % streams.len().max(1)) {
                    let _ = client.try_claim(&recipient, id);
                }
            }
            Op::Cancel(index) => {
                if let Some(id) = streams.get(index % streams.len().max(1)) {
                    let _ = client.try_cancel_stream(&admin, id);
                }
            }
            Op::Spend {
                amount,
                use_stream_category,
            } => {
                let category = if use_stream_category {
                    &stream_category
                } else {
                    &spend_category
                };
                let _ = client.try_governor_spend(&governor, &token, &spend_to, &amount, category);
            }
        }

        // Claims never exceed their stream's deposit.
        let mut total_claimed = 0i128;
        for id in &streams {
            let stream = client.get_stream(id).unwrap();
            assert!(stream.claimed_amount >= 0);
            assert!(stream.claimed_amount <= stream.deposit);
            total_claimed += stream.claimed_amount;
        }
        // Every claimed unit was actually paid out to the recipient.
        assert_eq!(token_client.balance(&recipient), total_claimed);

        // Streams and governor spends never exceed their category limits in the current period.
        assert!(client.get_category_spent_in_period(&stream_category) <= stream_limit);
        assert!(client.get_category_spent_in_period(&spend_category) <= spend_limit);
    }
}
