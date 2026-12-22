#![allow(clippy::unwrap_used, clippy::expect_used)]

use soroban_sdk::{testutils::Address as _, Address, BytesN, Env, Vec};
use zk_prover::circuit::AccessWitness;
use zk_verifier::vk::VerificationKey;
use zk_verifier::{Proof, ZkAccessHelper};

pub fn real_vk(env: &Env) -> VerificationKey {
    zk_prover::verification_key(env)
}

pub fn real_request(env: &Env, user: Address, seed: u8) -> zk_verifier::AccessRequest {
    let mut secret = [0u8; 32];
    secret[0] = seed;
    secret[31] = 0xAA;
    let commitment = zk_prover::commitment_for_secret(&secret);
    zk_prover::generate_proof(
        env,
        user,
        [seed; 32],
        AccessWitness { secret },
        &[&commitment],
        env.ledger().timestamp() + 1000,
    )
}

pub fn real_proof_and_inputs(env: &Env, seed: u8) -> (Proof, Vec<BytesN<32>>) {
    let request = real_request(env, Address::generate(env), seed);
    (request.proof, request.public_inputs)
}
