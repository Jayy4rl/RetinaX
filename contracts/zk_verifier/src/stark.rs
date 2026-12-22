//! Prototype STARK/FRI verifier for Soroban budget research.
//!
//! Enabled with `--features stark-prototype`. Checks a single queried FRI
//! folding path for a degree-<4 polynomial over an 8-element domain with two
//! Poseidon-committed folding layers. Research prototype only: a production
//! STARK verifier needs many queries, a Fiat-Shamir transcript and full Merkle
//! authentication paths.

extern crate alloc;
use alloc::vec::Vec as StdVec;
use ark_bn254::Fr;
use ark_ff::{FftField, Field};
use ark_serialize::CanonicalDeserialize;
use soroban_sdk::{BytesN, Env, Vec};

pub const TOY_FRI_DOMAIN_SIZE: u32 = 8;
pub const TOY_FRI_LAYERS: u32 = 2;
pub const TOY_FRI_PROOF_BYTES: usize = 32 * 9 + 4;

#[derive(Clone, Debug, Eq, PartialEq)]
#[soroban_sdk::contracttype]
pub struct ToyFriLayer {
    pub left: BytesN<32>,
    pub right: BytesN<32>,
    pub sibling_hash: BytesN<32>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[soroban_sdk::contracttype]
pub struct ToyFriProof {
    pub root: BytesN<32>,
    pub layer1_root: BytesN<32>,
    pub query_index: u32,
    pub layers: Vec<ToyFriLayer>,
    pub final_constant: BytesN<32>,
}

fn fr_from_be(env: &Env, bytes: &BytesN<32>) -> Option<Fr> {
    let arr = bytes.to_array();
    if crate::bn254::validate_fr_bytes(env, &arr).is_none() {
        return None;
    }
    let mut le = arr;
    le.reverse();
    Fr::deserialize_compressed(&le[..]).ok()
}

pub fn fr_to_be(env: &Env, value: &Fr) -> BytesN<32> {
    use ark_serialize::CanonicalSerialize;
    let mut le = [0u8; 32];
    value.serialize_compressed(&mut le[..]).expect("Fr serialize");
    le.reverse();
    BytesN::from_array(env, &le)
}

fn poseidon(env: &Env, a: &BytesN<32>, b: &BytesN<32>) -> BytesN<32> {
    let mut inputs = Vec::new(env);
    inputs.push_back(a.clone());
    inputs.push_back(b.clone());
    crate::verifier::PoseidonHasher::hash(env, &inputs)
}

pub fn toy_fri_domain() -> StdVec<Fr> {
    let generator = Fr::get_root_of_unity(TOY_FRI_DOMAIN_SIZE as u64)
        .expect("BN254 lacks an 8th root of unity");
    let mut domain = StdVec::with_capacity(TOY_FRI_DOMAIN_SIZE as usize);
    let mut x = Fr::from(1u64);
    for _ in 0..TOY_FRI_DOMAIN_SIZE {
        domain.push(x);
        x *= generator;
    }
    domain
}

fn merkle_root(env: &Env, layer: &[Fr]) -> BytesN<32> {
    let mut nodes: StdVec<BytesN<32>> = layer
        .chunks_exact(2)
        .map(|pair| poseidon(env, &fr_to_be(env, &pair[0]), &fr_to_be(env, &pair[1])))
        .collect();
    while nodes.len() > 1 {
        nodes = nodes
            .chunks_exact(2)
            .map(|pair| poseidon(env, &pair[0], &pair[1]))
            .collect();
    }
    nodes[0].clone()
}

fn fold(layer: &[Fr], beta: Fr, root: Fr) -> StdVec<Fr> {
    let inv_two = Fr::from(2u64).inverse().expect("2 invert");
    let half = layer.len() / 2;
    (0..half)
        .map(|j| {
            let x = root.pow([j as u64]);
            let folded = (layer[j] + layer[j + half]) * inv_two
                + beta * (layer[j] - layer[j + half]) * (x * inv_two).inverse().expect("x invert");
            folded
        })
        .collect()
}

pub fn prove_toy_fri(
    env: &Env,
    coefficients: &[Fr; 4],
    beta: Fr,
    query_index: u32,
) -> (ToyFriProof, BytesN<32>) {
    assert!(query_index < TOY_FRI_DOMAIN_SIZE);
    let domain = toy_fri_domain();
    let mut fold_root = domain[1];
    let mut layer: StdVec<Fr> = domain
        .iter()
        .map(|&x| {
            let mut acc = Fr::from(0u64);
            let mut power = Fr::from(1u64);
            for &c in coefficients {
                acc += c * power;
                power *= x;
            }
            acc
        })
        .collect();
    let root = merkle_root(env, &layer);
    let mut layer1_root = root.clone();
    let mut proof_layers = Vec::new(env);
    let mut index = query_index as usize;

    for round in 0..TOY_FRI_LAYERS {
        let half = layer.len() / 2;
        let pair_index = index % half;
        let side = index / half;
        let left = layer[pair_index];
        let right = layer[pair_index + half];
        let leaves: StdVec<BytesN<32>> = (0..half)
            .map(|j| poseidon(env, &fr_to_be(env, &layer[j]), &fr_to_be(env, &layer[j + half])))
            .collect();
        let _ = side;
        let sibling_hash = if leaves.len() == 4 {
            if pair_index < 2 {
                poseidon(env, &leaves[2], &leaves[3])
            } else {
                poseidon(env, &leaves[0], &leaves[1])
            }
        } else {
            leaves[(1 - (pair_index % 2)) as usize].clone()
        };
        std::eprintln!("PROVER round {round} pair={pair_index} leaves={} sibling={:?} root={:?}", leaves.len(), sibling_hash, root);
        proof_layers.push_back(ToyFriLayer {
            left: fr_to_be(env, &left),
            right: fr_to_be(env, &right),
            sibling_hash,
        });
        layer = fold(&layer, beta, fold_root);
        fold_root *= fold_root;
        index = pair_index;
        if round == 0 {
            layer1_root = merkle_root(env, &layer);
        }
    }

    (
        ToyFriProof {
            root: root.clone(),
            layer1_root,
            query_index,
            layers: proof_layers,
            final_constant: fr_to_be(env, &layer[0]),
        },
        root,
    )
}

pub fn verify_toy_fri(env: &Env, proof: &ToyFriProof, beta_bytes: &BytesN<32>) -> bool {
    std::eprintln!("ENTRY q={} layers={}", proof.query_index, proof.layers.len());
    if proof.query_index >= TOY_FRI_DOMAIN_SIZE || proof.layers.len() != TOY_FRI_LAYERS {
        return false;
    }
    std::eprintln!("beta_bytes={:?} valid={:?}", beta_bytes.to_array(), crate::bn254::validate_fr_bytes(env, &beta_bytes.to_array()));
    let beta = match fr_from_be(env, beta_bytes) {
        Some(v) => v,
        None => return false,
    };
    std::eprintln!("beta ok, q={}, layers={}", proof.query_index, proof.layers.len());
    let inv_two = Fr::from(2u64).inverse().expect("2 invert");
    let domain = toy_fri_domain();
    let mut root = domain[1];
    let index = proof.query_index as usize;

    for round in 0..TOY_FRI_LAYERS {
        let half = (TOY_FRI_DOMAIN_SIZE >> round) as usize / 2;
        let pair_index = index % half;
        let side = index / half;
        let layer = match proof.layers.get(round) {
            Some(l) => l,
            None => return false,
        };
        let left = match fr_from_be(env, &layer.left) {
            Some(v) => v,
            None => return false,
        };
        let right = match fr_from_be(env, &layer.right) {
            Some(v) => v,
            None => return false,
        };
        let leaf_hash = poseidon(env, &layer.left, &layer.right);
        let computed = if pair_index < half / 2 {
            poseidon(env, &leaf_hash, &layer.sibling_hash)
        } else {
            poseidon(env, &layer.sibling_hash, &leaf_hash)
        };
        let expected = if round == 0 {
            &proof.root
        } else {
            &proof.layer1_root
        };
        std::eprintln!("round {round}: computed={computed:?} expected={expected:?}");
        if computed != *expected {
            return false;
        }
        let x = root.pow([pair_index as u64]);
        let folded = (left + right) * inv_two
            + beta * (left - right) * (x * inv_two).inverse().expect("x invert");
        if round + 1 < TOY_FRI_LAYERS {
            let next = match proof.layers.get(round + 1) {
                Some(n) => n,
                None => return false,
            };
            let indexed = if side == 0 { &next.left } else { &next.right };
            std::eprintln!("round {round}: folded={:?} indexed={indexed:?}", fr_to_be(env, &folded));
            if fr_to_be(env, &folded) != *indexed {
                return false;
            }
        } else if proof.final_constant != fr_to_be(env, &folded) {
            std::eprintln!("final: constant={:?} folded={:?}", proof.final_constant, fr_to_be(env, &folded));
            return false;
        }
        root *= root;
    }
    true
}
