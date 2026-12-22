//! Shared BN254 point encoding, validation and pairing helpers backed by
//! Soroban's `crypto::bn254` host functions.

use crate::vk::{G1Point, G2Point};
use ark_bn254::{Fq, Fq2, Fr as ArkFr, G1Affine as ArkG1Affine, G2Affine as ArkG2Affine};
use ark_serialize::CanonicalDeserialize;
use soroban_sdk::{
    crypto::bn254::{Bn254G1Affine, Bn254G2Affine, Fr},
    BytesN, Env, Vec,
};

const FP_SIZE: usize = 32;
const G1_SIZE: usize = 64;
const G2_SIZE: usize = 128;

/// Serializes a `G1Point` in Soroban/Ethereum uncompressed form (`x || y`, big-endian).
pub fn g1_to_bytes(point: &G1Point) -> [u8; G1_SIZE] {
    let mut out = [0u8; G1_SIZE];
    out[0..FP_SIZE].copy_from_slice(&point.x.to_array());
    out[FP_SIZE..G1_SIZE].copy_from_slice(&point.y.to_array());
    out
}

/// Serializes a `G2Point` in Soroban/Ethereum uncompressed form.
///
/// Our `G2Point` stores each Fp2 coordinate as `(c0, c1)`, while the host expects
/// `be(c1) || be(c0)` for each of X and Y.
pub fn g2_to_bytes(point: &G2Point) -> [u8; G2_SIZE] {
    let mut out = [0u8; G2_SIZE];
    out[0..FP_SIZE].copy_from_slice(&point.x.1.to_array());
    out[FP_SIZE..2 * FP_SIZE].copy_from_slice(&point.x.0.to_array());
    out[2 * FP_SIZE..3 * FP_SIZE].copy_from_slice(&point.y.1.to_array());
    out[3 * FP_SIZE..G2_SIZE].copy_from_slice(&point.y.0.to_array());
    out
}

/// Checks that the top two flag bits of an Ethereum-encoded point are unset
/// and that the point is not the point at infinity.
fn flags_and_infinity_ok(bytes: &[u8]) -> bool {
    bytes[0] & 0xC0 == 0 && bytes.iter().any(|&b| b != 0)
}

fn fp_from_be(be: &[u8]) -> Option<Fq> {
    let mut le = [0u8; FP_SIZE];
    le.copy_from_slice(be);
    le.reverse();
    Fq::deserialize_uncompressed(&le[..]).ok()
}

fn fp2_from_be(be: &[u8]) -> Option<Fq2> {
    let mut le = [0u8; 2 * FP_SIZE];
    le.copy_from_slice(be);
    le.reverse();
    Fq2::deserialize_uncompressed(&le[..]).ok()
}

/// Validates that `bytes` is a non-infinity G1 point on the BN254 curve and in the prime-order subgroup.
pub fn validate_g1_bytes(bytes: &[u8; G1_SIZE]) -> bool {
    if !flags_and_infinity_ok(bytes) {
        return false;
    }
    let (Some(x), Some(y)) = (fp_from_be(&bytes[0..FP_SIZE]), fp_from_be(&bytes[FP_SIZE..G1_SIZE]))
    else {
        return false;
    };
    let pt = ArkG1Affine::new_unchecked(x, y);
    pt.is_on_curve() && pt.is_in_correct_subgroup_assuming_on_curve()
}

/// Validates that `bytes` is a non-infinity G2 point on the twist curve and in the G2 subgroup.
pub fn validate_g2_bytes(bytes: &[u8; G2_SIZE]) -> bool {
    if !flags_and_infinity_ok(bytes) {
        return false;
    }
    let (Some(x), Some(y)) = (
        fp2_from_be(&bytes[0..2 * FP_SIZE]),
        fp2_from_be(&bytes[2 * FP_SIZE..G2_SIZE]),
    ) else {
        return false;
    };
    let pt = ArkG2Affine::new_unchecked(x, y);
    pt.is_on_curve() && pt.is_in_correct_subgroup_assuming_on_curve()
}

/// Validates that `bytes` encodes a canonical BN254 scalar field element `< r`.
pub fn validate_fr_bytes(env: &Env, bytes: &[u8; FP_SIZE]) -> Option<Fr> {
    let mut le = [0u8; FP_SIZE];
    le.copy_from_slice(bytes);
    le.reverse();
    if ArkFr::deserialize_uncompressed(&le[..]).is_err() {
        return None;
    }
    Some(Fr::from_bytes(BytesN::from_array(env, bytes)))
}

/// Converts a validated `G1Point` to a host `Bn254G1Affine`.
pub fn g1_to_host(env: &Env, point: &G1Point) -> Option<Bn254G1Affine> {
    let bytes = g1_to_bytes(point);
    if !validate_g1_bytes(&bytes) {
        return None;
    }
    Some(Bn254G1Affine::from_bytes(BytesN::from_array(env, &bytes)))
}

/// Converts a validated `G2Point` to a host `Bn254G2Affine`.
pub fn g2_to_host(env: &Env, point: &G2Point) -> Option<Bn254G2Affine> {
    let bytes = g2_to_bytes(point);
    if !validate_g2_bytes(&bytes) {
        return None;
    }
    Some(Bn254G2Affine::from_bytes(BytesN::from_array(env, &bytes)))
}

/// Runs Soroban's multi-pairing check. All inputs must have been validated first
/// so the host never traps on malformed curve points.
pub fn pairing_check(
    env: &Env,
    vp1: Vec<Bn254G1Affine>,
    vp2: Vec<Bn254G2Affine>,
) -> bool {
    if vp1.len() != vp2.len() || vp1.is_empty() {
        return false;
    }
    env.crypto().bn254().pairing_check(vp1, vp2)
}
