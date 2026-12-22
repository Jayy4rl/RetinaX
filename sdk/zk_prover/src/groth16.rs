//! Client-side Groth16 setup and prover over BN254 for the ZK access circuit.
//!
//! Uses arkworks (`ark-bn254`, `ark-ec`, `ark-poly`, `ark-relations`) on the client
//! so the private witness never leaves the device. The verification key produced by
//! [`setup`] is encoded in the exact format expected by `zk_verifier::Bn254Verifier`.

extern crate alloc;
use alloc::vec::Vec;
use ark_bn254::{Bn254, Fq, Fq2, Fr, G1Affine, G1Projective, G2Affine, G2Projective};
use ark_ec::{pairing::Pairing, AffineRepr, CurveGroup, PrimeGroup};
use ark_ff::{Field, PrimeField, Zero};
use ark_poly::{
    univariate::DensePolynomial, DenseUVPolynomial, EvaluationDomain, Polynomial,
    Radix2EvaluationDomain,
};
use ark_relations::r1cs::{ConstraintMatrices, ConstraintSystemRef, Matrix};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use core::ops::Mul;
use soroban_sdk::{BytesN, Env};
use zk_verifier::vk::{G1Point, G2Point, VerificationKey};

/// Toxic waste parameters for the circuit-specific Groth16 setup.
#[derive(Clone, Debug)]
pub struct ToxicWaste {
    pub alpha: Fr,
    pub beta: Fr,
    pub gamma: Fr,
    pub delta: Fr,
    pub tau: Fr,
}

/// Derives deterministic toxic waste from a 32-byte setup seed.
///
/// Production deployments must generate these from a multi-party computation
/// ceremony and discard the seed; deterministic derivation is for reproducible
/// prototypes and test fixtures only.
pub fn toxic_waste_from_seed(seed: &[u8; 32]) -> ToxicWaste {
    fn derive(seed: &[u8; 32], tag: u8) -> Fr {
        let mut buf = [0u8; 48];
        buf[..32].copy_from_slice(seed);
        let mut x = u64::from_le_bytes(buf[32..40].try_into().unwrap())
            ^ u64::from(tag).wrapping_mul(0x9e3779b97f4a7c15);
        for chunk in buf[32..48].chunks_exact_mut(8) {
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            chunk.copy_from_slice(&(x.wrapping_mul(0x2545F4914F6CDD1D)).to_le_bytes());
        }
        Fr::from_be_bytes_mod_order(&buf)
    }
    ToxicWaste {
        alpha: derive(seed, 1) + Fr::from(1u64),
        beta: derive(seed, 2) + Fr::from(1u64),
        gamma: derive(seed, 3) + Fr::from(1u64),
        delta: derive(seed, 4) + Fr::from(1u64),
        tau: derive(seed, 5) + Fr::from(1u64),
    }
}

/// Groth16 proving key for a fixed R1CS shape.
#[derive(Clone, Debug)]
pub struct ProvingKey {
    pub a_query: Vec<Fr>,
    pub b_query: Vec<Fr>,
    pub c_query: Vec<Fr>,
    pub alpha: Fr,
    pub beta: Fr,
    pub delta: Fr,
    pub num_instance_variables: usize,
    pub domain_size: usize,
    pub tau: Fr,
}

/// Groth16 proof `(A, B, C)`.
#[derive(Clone, Debug)]
pub struct Groth16Proof {
    pub a: G1Affine,
    pub b: G2Affine,
    pub c: G1Affine,
}

/// Converts an arkworks `G1Affine` to Soroban's uncompressed BE representation.
pub fn g1_to_bytes(point: &G1Affine) -> [u8; 64] {
    let mut out = [0u8; 64];
    let mut x = [0u8; 32];
    let mut y = [0u8; 32];
    point.x.serialize_compressed(&mut x[..]).expect("Fq serialize");
    point.y.serialize_compressed(&mut y[..]).expect("Fq serialize");
    x.reverse();
    y.reverse();
    out[0..32].copy_from_slice(&x);
    out[32..64].copy_from_slice(&y);
    out
}

/// Converts an arkworks `G2Affine` to the contract's `G2Point` encoding
/// (`be(x.c0) || be(x.c1) || be(y.c0) || be(y.c1)`); the on-chain verifier
/// converts this to the Soroban host's `c1 || c0` form.
pub fn g2_to_bytes(point: &G2Affine) -> [u8; 128] {
    let mut out = [0u8; 128];
    let limbs = [point.x.c0, point.x.c1, point.y.c0, point.y.c1];
    for (i, limb) in limbs.iter().enumerate() {
        let mut buf = [0u8; 32];
        limb.serialize_compressed(&mut buf[..]).expect("Fq serialize");
        buf.reverse();
        out[i * 32..(i + 1) * 32].copy_from_slice(&buf);
    }
    out
}

fn fp_from_be(bytes: &[u8]) -> Fq {
    let mut le = [0u8; 32];
    le.copy_from_slice(bytes);
    le.reverse();
    Fq::deserialize_compressed(&le[..]).expect("valid Fq")
}

/// Converts a Soroban `G1Point` to an arkworks `G1Affine`.
pub fn g1_from_point(point: &G1Point) -> G1Affine {
    let mut bytes = [0u8; 64];
    bytes[0..32].copy_from_slice(&point.x.to_array());
    bytes[32..64].copy_from_slice(&point.y.to_array());
    G1Affine::new_unchecked(fp_from_be(&bytes[0..32]), fp_from_be(&bytes[32..64]))
}

/// Converts a Soroban `G2Point` to an arkworks `G2Affine`.
pub fn g2_from_point(point: &G2Point) -> G2Affine {
    let mut bytes = [0u8; 128];
    bytes[0..32].copy_from_slice(&point.x.0.to_array());
    bytes[32..64].copy_from_slice(&point.x.1.to_array());
    bytes[64..96].copy_from_slice(&point.y.0.to_array());
    bytes[96..128].copy_from_slice(&point.y.1.to_array());
    G2Affine::new_unchecked(
        Fq2::new(fp_from_be(&bytes[0..32]), fp_from_be(&bytes[32..64])),
        Fq2::new(fp_from_be(&bytes[64..96]), fp_from_be(&bytes[96..128])),
    )
}

fn dot(row: &[(Fr, usize)], z: &[Fr]) -> Fr {
    let mut acc = Fr::zero();
    for &(coeff, idx) in row {
        acc += coeff * z[idx];
    }
    acc
}

fn evaluate_queries(
    matrices: &ConstraintMatrices<Fr>,
    lagrange: &[Fr],
) -> (Vec<Fr>, Vec<Fr>, Vec<Fr>) {
    let num_vars = matrices.num_instance_variables + matrices.num_witness_variables;
    let mut a_query = alloc::vec![Fr::zero(); num_vars];
    let mut b_query = alloc::vec![Fr::zero(); num_vars];
    let mut c_query = alloc::vec![Fr::zero(); num_vars];
    accumulate(&matrices.a, lagrange, &mut a_query);
    accumulate(&matrices.b, lagrange, &mut b_query);
    accumulate(&matrices.c, lagrange, &mut c_query);
    (a_query, b_query, c_query)
}

fn accumulate(matrix: &Matrix<Fr>, lagrange: &[Fr], query: &mut [Fr]) {
    for (k, row) in matrix.iter().enumerate() {
        let lk = lagrange[k];
        for &(coeff, idx) in row {
            query[idx] += coeff * lk;
        }
    }
}

fn g1_point(env: &Env, point: G1Affine) -> G1Point {
    let bytes = g1_to_bytes(&point);
    let x: [u8; 32] = bytes[0..32].try_into().unwrap();
    let y: [u8; 32] = bytes[32..64].try_into().unwrap();
    G1Point {
        x: BytesN::from_array(env, &x),
        y: BytesN::from_array(env, &y),
    }
}

fn g2_point(env: &Env, point: G2Affine) -> G2Point {
    let bytes = g2_to_bytes(&point);
    G2Point {
        x: (
            BytesN::from_array(env, &bytes[0..32].try_into().unwrap()),
            BytesN::from_array(env, &bytes[32..64].try_into().unwrap()),
        ),
        y: (
            BytesN::from_array(env, &bytes[64..96].try_into().unwrap()),
            BytesN::from_array(env, &bytes[96..128].try_into().unwrap()),
        ),
    }
}

/// Performs circuit-specific Groth16 setup and returns `(proving_key, verification_key)`.
pub fn setup(env: &Env, cs: ConstraintSystemRef<Fr>, waste: &ToxicWaste) -> (ProvingKey, VerificationKey) {
    let borrowed = cs.borrow().expect("constraint system");
    let matrices = borrowed.to_matrices().expect("R1CS matrices");
    let num_constraints = matrices.num_constraints;
    let domain = Radix2EvaluationDomain::<Fr>::new(num_constraints).expect("evaluation domain");
    let lagrange = domain.evaluate_all_lagrange_coefficients(waste.tau);
    let (a_query, b_query, c_query) = evaluate_queries(&matrices, &lagrange);

    let g1 = G1Projective::generator();
    let g2 = G2Projective::generator();
    let gamma_inv = waste.gamma.inverse().expect("gamma inverse");

    let mut ic = soroban_sdk::Vec::new(env);
    for i in 0..matrices.num_instance_variables {
        let value = (waste.beta * a_query[i] + waste.alpha * b_query[i] + c_query[i]) * gamma_inv;
        ic.push_back(g1_point(env, (g1.mul(value)).into_affine()));
    }

    let vk = VerificationKey {
        alpha_g1: g1_point(env, (g1.mul(waste.alpha)).into_affine()),
        beta_g2: g2_point(env, (g2.mul(waste.beta)).into_affine()),
        gamma_g2: g2_point(env, (g2.mul(waste.gamma)).into_affine()),
        delta_g2: g2_point(env, (g2.mul(waste.delta)).into_affine()),
        ic,
    };

    let pk = ProvingKey {
        a_query,
        b_query,
        c_query,
        alpha: waste.alpha,
        beta: waste.beta,
        delta: waste.delta,
        num_instance_variables: matrices.num_instance_variables,
        domain_size: domain.size(),
        tau: waste.tau,
    };
    (pk, vk)
}

/// Generates a Groth16 proof for a constraint system with an assigned witness.
pub fn prove(pk: &ProvingKey, cs: ConstraintSystemRef<Fr>) -> Groth16Proof {
    let borrowed = cs.borrow().expect("constraint system");
    let matrices = borrowed.to_matrices().expect("R1CS matrices");
    let mut z = borrowed.instance_assignment.clone();
    z.extend_from_slice(&borrowed.witness_assignment);
    z.resize(pk.a_query.len(), Fr::zero());

    let domain = Radix2EvaluationDomain::<Fr>::new(pk.domain_size).expect("evaluation domain");
    let mut a_evals = alloc::vec![Fr::zero(); domain.size()];
    let mut b_evals = alloc::vec![Fr::zero(); domain.size()];
    let mut c_evals = alloc::vec![Fr::zero(); domain.size()];
    for k in 0..matrices.num_constraints {
        a_evals[k] = dot(&matrices.a[k], &z);
        b_evals[k] = dot(&matrices.b[k], &z);
        c_evals[k] = dot(&matrices.c[k], &z);
    }
    let a_poly = DensePolynomial::from_coefficients_vec(domain.ifft(&a_evals));
    let b_poly = DensePolynomial::from_coefficients_vec(domain.ifft(&b_evals));
    let c_poly = DensePolynomial::from_coefficients_vec(domain.ifft(&c_evals));
    let vanishing = DensePolynomial::from(domain.vanishing_polynomial());
    let quotient = (&a_poly * &b_poly - &c_poly) / &vanishing;
    let h_tau = quotient.evaluate(&pk.tau);
    let z_tau = vanishing.evaluate(&pk.tau);

    let mut a_tau = Fr::zero();
    let mut b_tau = Fr::zero();
    for (j, &val) in z.iter().enumerate() {
        a_tau += val * pk.a_query[j];
        b_tau += val * pk.b_query[j];
    }

    let mut inst_contrib = Fr::zero();
    for i in 0..pk.num_instance_variables {
        inst_contrib += z[i] * (pk.beta * pk.a_query[i] + pk.alpha * pk.b_query[i] + pk.c_query[i]);
    }
    let delta_inv = pk.delta.inverse().expect("delta inverse");
    let c_scalar = (pk.beta * a_tau + pk.alpha * b_tau + c_poly.evaluate(&pk.tau)
        + h_tau * z_tau - inst_contrib) * delta_inv;
    Groth16Proof {
        a: (G1Projective::generator().mul(pk.alpha + a_tau)).into_affine(),
        b: (G2Projective::generator().mul(pk.beta + b_tau)).into_affine(),
        c: (G1Projective::generator().mul(c_scalar)).into_affine(),
    }
}

/// Verifies the Groth16 pairing equation locally using arkworks (used by tests).
pub fn verify_locally(vk: &VerificationKey, proof: &Groth16Proof, public_inputs: &[Fr]) -> bool {
    let mut acc = g1_from_point(&vk.ic.get(0).expect("ic0")).into_group();
    for (i, &input) in public_inputs.iter().enumerate() {
        acc += g1_from_point(&vk.ic.get((i + 1) as u32).expect("ic"))
            .mul_bigint(input.into_bigint());
    }
    let lhs = Bn254::pairing(proof.a, proof.b).0;
    let rhs = Bn254::pairing(g1_from_point(&vk.alpha_g1), g2_from_point(&vk.beta_g2)).0
        * Bn254::pairing(acc.into_affine(), g2_from_point(&vk.gamma_g2)).0
        * Bn254::pairing(proof.c, g2_from_point(&vk.delta_g2)).0;
    lhs == rhs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circuit::ZkAccessCircuit;

    #[test]
    fn test_local_groth16_pairing() {
        let env = Env::default();
        let waste = toxic_waste_from_seed(&[7u8; 32]);
        let cs = ZkAccessCircuit::build_cs(Fr::from(0u64));
        let (pk, vk) = setup(&env, cs, &waste);
        let secret = Fr::from(12345u64);
        let commitment = ZkAccessCircuit::commitment(secret);
        let cs = ZkAccessCircuit::witness_cs(secret).unwrap();
        assert!(cs.is_satisfied().unwrap());
        let proof = prove(&pk, cs);
        assert!(verify_locally(&vk, &proof, &[commitment]));
        assert!(!verify_locally(&vk, &proof, &[commitment + Fr::from(1u64)]));
    }
}
