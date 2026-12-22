#![no_std]

extern crate alloc;

pub mod circuit;
pub mod groth16;

use ark_bn254::Fr;
use ark_ff::PrimeField;
use circuit::{AccessWitness, ZkAccessCircuit};
use groth16::{g1_to_bytes, g2_to_bytes, prove, setup, toxic_waste_from_seed, Groth16Proof, ProvingKey, ToxicWaste};
use soroban_sdk::{Address, Env};
use zk_verifier::{vk::VerificationKey, AccessRequest, ZkAccessHelper};

/// Deterministic setup seed used by [`generate_proof`] and [`verification_key`].
///
/// Production deployments should call [`ZkProver::new`] with the secret seed
/// output from a trusted setup ceremony and register [`ZkProver::verification_key`]
/// on-chain via `ZkVerifierContract::set_verification_key`.
pub const DEFAULT_SETUP_SEED: [u8; 32] = [0x52; 32];

/// Client-side Groth16 prover for the ZK access circuit.
pub struct ZkProver {
    pub proving_key: ProvingKey,
    pub verification_key: VerificationKey,
    pub waste: ToxicWaste,
}

impl ZkProver {
    /// Runs the circuit-specific Groth16 setup from a 32-byte toxic-waste seed.
    pub fn new(env: &Env, seed: [u8; 32]) -> Self {
        let waste = toxic_waste_from_seed(&seed);
        let cs = ZkAccessCircuit::build_cs(Fr::from(0u64));
        let (proving_key, verification_key) = setup(env, cs, &waste);
        Self {
            proving_key,
            verification_key,
            waste,
        }
    }

    /// Returns the verification key matching this prover's proving key.
    pub fn verification_key(&self, env: &Env) -> VerificationKey {
        let mut ic = soroban_sdk::Vec::new(env);
        for point in self.verification_key.ic.iter() {
            ic.push_back(point.clone());
        }
        VerificationKey {
            alpha_g1: self.verification_key.alpha_g1.clone(),
            beta_g2: self.verification_key.beta_g2.clone(),
            gamma_g2: self.verification_key.gamma_g2.clone(),
            delta_g2: self.verification_key.delta_g2.clone(),
            ic,
        }
    }

    /// Generates a real Groth16 proof for `witness` bound to `public_inputs`.
    pub fn generate_proof(
        &self,
        env: &Env,
        user: Address,
        resource_id: [u8; 32],
        witness: &AccessWitness,
        public_inputs: &[&[u8; 32]],
        expires_at: u64,
    ) -> AccessRequest {
        let secret = Fr::from_be_bytes_mod_order(&witness.secret);
        let cs = ZkAccessCircuit::witness_cs(secret).expect("access circuit witness synthesis");
        let mut assigned = cs.borrow_mut().expect("constraint system");
        if let Some(&pi) = public_inputs.first() {
            assigned.instance_assignment[1] = Fr::from_be_bytes_mod_order(pi);
        }
        drop(assigned);

        let proof: Groth16Proof = prove(&self.proving_key, cs);
        ZkAccessHelper::create_request(
            env,
            user,
            resource_id,
            g1_to_bytes(&proof.a),
            g2_to_bytes(&proof.b),
            g1_to_bytes(&proof.c),
            public_inputs,
            expires_at,
        )
    }
}

/// Returns the verification key for the default setup seed.
pub fn verification_key(env: &Env) -> VerificationKey {
    ZkProver::new(env, DEFAULT_SETUP_SEED).verification_key(env)
}

/// Generates a real Groth16 proof using the default setup.
///
/// The private `witness` stays on the client; only the resulting proof points and
/// public inputs are placed in the returned [`AccessRequest`].
pub fn generate_proof(
    env: &Env,
    user: Address,
    resource_id: [u8; 32],
    witness: AccessWitness,
    public_inputs: &[&[u8; 32]],
    expires_at: u64,
) -> AccessRequest {
    let prover = ZkProver::new(env, DEFAULT_SETUP_SEED);
    prover.generate_proof(env, user, resource_id, &witness, public_inputs, expires_at)
}

/// Convenience helper returning the 32-byte public commitment for a witness secret.
pub fn commitment_for_secret(secret: &[u8; 32]) -> [u8; 32] {
    let secret_fr = Fr::from_be_bytes_mod_order(secret);
    let commitment = ZkAccessCircuit::commitment(secret_fr);
    let mut le = [0u8; 32];
    use ark_serialize::CanonicalSerialize;
    commitment
        .serialize_compressed(&mut le[..])
        .expect("Fr serialization");
    le.reverse();
    le
}

/// Returns the number of constraints in the access circuit.
pub fn circuit_constraint_count() -> usize {
    ZkAccessCircuit::num_constraints()
}
