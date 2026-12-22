//! Client-side ZK access circuit and its R1CS representation.
//!
//! The access circuit proves knowledge of a private `secret` whose MiMC-5/pow-5
//! algebraic commitment equals the public input, without revealing the secret.
//!
//! ```text
//! x_0 = secret
//! for r in 0..ROUNDS:
//!     t2 = x_r * x_r
//!     t4 = t2 * t2
//!     x_{r+1} = t4 * x_r + ROUND_CONSTANTS[r]
//! public commitment = x_ROUNDS
//! ```

use ark_bn254::Fr;
use ark_ff::PrimeField;
use ark_relations::r1cs::{ConstraintSystem, ConstraintSystemRef, SynthesisError, Variable};

/// Number of MiMC-5 rounds in the access circuit.
pub const ROUNDS: usize = 3;

/// Domain-separation round constants (fixed, public).
pub const ROUND_CONSTANTS: [u64; ROUNDS] = [
    0x9e3779b97f4a7c15,
    0xbf58476d1ce4e5b9,
    0x94d049bb133111eb,
];

/// Private inputs (witness) for the ZK access circuit.
#[derive(Clone, Debug)]
pub struct AccessWitness {
    pub secret: [u8; 32],
}

/// A R1CS representation of the access circuit.
pub struct ZkAccessCircuit;

impl ZkAccessCircuit {
    /// Computes the commitment to `secret` in the BN254 scalar field.
    pub fn commitment(secret: Fr) -> Fr {
        let mut x = secret;
        for &c in ROUND_CONSTANTS.iter() {
            let x2 = x * x;
            let x4 = x2 * x2;
            x = x4 * x + Fr::from(c);
        }
        x
    }

    /// Computes the commitment from a 32-byte secret, reducing modulo `r` if needed.
    pub fn commitment_from_bytes(secret: &[u8; 32]) -> Fr {
        Self::commitment(Fr::from_be_bytes_mod_order(secret))
    }

    /// Returns `true` if the witness satisfies the circuit for the given public commitment.
    pub fn validate(witness: &AccessWitness, public_inputs: &[&[u8; 32]]) -> bool {
        if public_inputs.is_empty() {
            return false;
        }
        let secret = Fr::from_be_bytes_mod_order(&witness.secret);
        let commitment = Fr::from_be_bytes_mod_order(public_inputs[0]);
        Self::commitment(secret) == commitment
    }

    /// Builds a constraint system for the access circuit with the public commitment
    /// already allocated as instance variable 1.
    pub fn build_cs(commitment: Fr) -> ConstraintSystemRef<Fr> {
        let cs = ConstraintSystem::<Fr>::new_ref();
        let commitment_var = cs.new_input_variable(|| Ok(commitment)).unwrap();
        let one = Variable::One;
        let secret = cs.new_witness_variable(|| Ok(Fr::from(0u64))).unwrap();

        let mut x = secret;
        for &c in ROUND_CONSTANTS.iter() {
            let t2 = cs.new_witness_variable(|| Ok(Fr::from(0u64))).unwrap();
            let t4 = cs.new_witness_variable(|| Ok(Fr::from(0u64))).unwrap();
            let next = cs.new_witness_variable(|| Ok(Fr::from(0u64))).unwrap();

            // t2 = x * x
            cs.enforce_constraint(ark_relations::lc!() + x, ark_relations::lc!() + x, ark_relations::lc!() + t2)
                .unwrap();
            // t4 = t2 * t2
            cs.enforce_constraint(ark_relations::lc!() + t2, ark_relations::lc!() + t2, ark_relations::lc!() + t4)
                .unwrap();
            // next = t4 * x + c
            cs.enforce_constraint(
                ark_relations::lc!() + t4,
                ark_relations::lc!() + x,
                ark_relations::lc!() + next + (-Fr::from(c), one),
            )
            .unwrap();
            x = next;
        }

        cs.enforce_constraint(
            ark_relations::lc!() + x,
            ark_relations::lc!() + one,
            ark_relations::lc!() + commitment_var,
        )
        .unwrap();

        cs
    }

    /// Assigns the private witness to a freshly built constraint system.
    pub fn witness_cs(secret: Fr) -> Result<ConstraintSystemRef<Fr>, SynthesisError> {
        let commitment = Self::commitment(secret);
        let cs = ConstraintSystem::<Fr>::new_ref();
        let commitment_var = cs.new_input_variable(|| Ok(commitment))?;
        let mut x = cs.new_witness_variable(|| Ok(secret))?;

        for &c in ROUND_CONSTANTS.iter() {
            let x_val = cs
                .borrow()
                .ok_or(SynthesisError::Unsatisfiable)?
                .assigned_value(x)
                .ok_or(SynthesisError::AssignmentMissing)?;
            let t2_val = x_val * x_val;
            let t4_val = t2_val * t2_val;
            let next_val = t4_val * x_val + Fr::from(c);

            let t2 = cs.new_witness_variable(|| Ok(t2_val))?;
            let t4 = cs.new_witness_variable(|| Ok(t4_val))?;
            let next = cs.new_witness_variable(|| Ok(next_val))?;

            cs.enforce_constraint(ark_relations::lc!() + x, ark_relations::lc!() + x, ark_relations::lc!() + t2)?;
            cs.enforce_constraint(ark_relations::lc!() + t2, ark_relations::lc!() + t2, ark_relations::lc!() + t4)?;
            cs.enforce_constraint(
                ark_relations::lc!() + t4,
                ark_relations::lc!() + x,
                ark_relations::lc!() + next + (-Fr::from(c), Variable::One),
            )?;
            x = next;
        }

        cs.enforce_constraint(
            ark_relations::lc!() + x,
            ark_relations::lc!() + Variable::One,
            ark_relations::lc!() + commitment_var,
        )?;

        Ok(cs)
    }

    /// Returns the number of R1CS constraints in the access circuit.
    pub fn num_constraints() -> usize {
        Self::build_cs(Fr::from(0u64)).num_constraints()
    }

    /// Returns the number of R1CS variables (instance + witness) in the access circuit.
    pub fn num_variables() -> usize {
        let cs = Self::build_cs(Fr::from(0u64));
        cs.num_instance_variables() + cs.num_witness_variables()
    }
}
