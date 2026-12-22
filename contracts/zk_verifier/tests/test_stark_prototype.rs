#![cfg(feature = "stark-prototype")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ark_bn254::Fr;
use soroban_sdk::Env;
use zk_verifier::stark::{
    fr_to_be, prove_toy_fri, verify_toy_fri, ToyFriProof, TOY_FRI_PROOF_BYTES,
};

#[test]
fn test_toy_fri_prototype_budget() {
    let env = Env::default();
    let coefficients = [
        Fr::from(7u64),
        Fr::from(11u64),
        Fr::from(13u64),
        Fr::from(17u64),
    ];
    let beta = Fr::from(3u64);
    let (proof, _) = prove_toy_fri(&env, &coefficients, beta, 5);
    let beta_bytes = fr_to_be(&env, &beta);

    let mut budget = env.cost_estimate().budget();
    budget.reset_default();
    budget.reset_tracker();
    assert!(verify_toy_fri(&env, &proof, &beta_bytes));
    let cpu = budget.cpu_instruction_cost();
    println!("toy_fri verify cpu_instruction_cost={cpu} proof_bytes={TOY_FRI_PROOF_BYTES}");

    let mut tampered = proof.clone();
    let mut left = tampered.layers.get(0).unwrap().left.to_array();
    left[0] ^= 0x01;
    let mut layer0 = tampered.layers.get(0).unwrap();
    layer0.left = soroban_sdk::BytesN::from_array(&env, &left);
    tampered.layers.set(0, layer0);
    assert!(!verify_toy_fri(&env, &tampered, &beta_bytes));

    let _: ToyFriProof = proof;
}
