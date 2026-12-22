#![allow(clippy::unwrap_used, clippy::expect_used)]

use soroban_sdk::{testutils::Address as _, Address, BytesN, Env};
use zk_prover::circuit::AccessWitness;
use zk_prover::{commitment_for_secret, generate_proof, verification_key};
use zk_verifier::{ZkVerifierContract, ZkVerifierContractClient};

#[test]
fn test_real_groth16_proof_accepted_by_on_chain_verifier() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ZkVerifierContract, ());
    let client = ZkVerifierContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.initialize(&admin);
    client.set_verification_key(&admin, &verification_key(&env));

    let user = Address::generate(&env);
    let resource_id = [7u8; 32];
    let mut secret = [0u8; 32];
    secret[0] = 1;
    secret[31] = 0xAA;
    let commitment = commitment_for_secret(&secret);

    let request = generate_proof(
        &env,
        user.clone(),
        resource_id,
        AccessWitness { secret },
        &[&commitment],
        env.ledger().timestamp() + 1000,
    );

    assert!(client.verify_access(&request));
    assert!(client.get_audit_record(&user, &BytesN::from_array(&env, &resource_id)).is_some());

    let mut tampered = request.clone();
    tampered.nonce = 1;
    let mut a_x = tampered.proof.a.x.to_array();
    a_x[31] ^= 0x01;
    tampered.proof.a.x = BytesN::from_array(&env, &a_x);
    assert_ne!(client.try_verify_access(&tampered), Ok(Ok(true)));

    let mut tampered_pi = request.clone();
    tampered_pi.nonce = 1;
    let mut pi = tampered_pi.public_inputs.get(0).unwrap().to_array();
    pi[31] ^= 0x01;
    tampered_pi.public_inputs.set(0, BytesN::from_array(&env, &pi));
    assert_eq!(client.try_verify_access(&tampered_pi), Ok(Ok(false)));
}

#[test]
fn test_wrong_witness_proof_rejected_on_chain() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ZkVerifierContract, ());
    let client = ZkVerifierContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.initialize(&admin);
    client.set_verification_key(&admin, &verification_key(&env));

    let mut secret = [0u8; 32];
    secret[0] = 1;
    let commitment = commitment_for_secret(&secret);

    let mut wrong = [0u8; 32];
    wrong[0] = 2;
    let request = generate_proof(
        &env,
        Address::generate(&env),
        [8u8; 32],
        AccessWitness { secret: wrong },
        &[&commitment],
        env.ledger().timestamp() + 1000,
    );

    assert_eq!(client.try_verify_access(&request), Ok(Ok(false)));
}
