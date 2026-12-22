//! Issue #423 / #603 — state channel signature validation.
//!
//! Every update to a channel must be signed by both parties over one canonical
//! message (channel id, value, nonce, network and contract address). These
//! tests cover valid signatures, missing, forged, tampered and replayed ones,
//! and strictly increasing nonces.

use super::*;
use crate::settlement::BatchRecordInput;
use crate::test_support::{Party, OP_CLOSE, OP_REBALANCE, OP_STATE};
use soroban_sdk::{testutils::Address as _, Address, BytesN, Env, Vec};

extern crate std;

/// Mock of the `vision_records` contract used by `settle`.
#[soroban_sdk::contract]
pub struct SignatureTestVisionRecords;

#[soroban_sdk::contractimpl]
impl SignatureTestVisionRecords {
    pub fn add_records(
        _env: Env,
        _provider: Address,
        _records: Vec<BatchRecordInput>,
    ) -> Result<Vec<u64>, common::CommonError> {
        Ok(Vec::new(&_env))
    }
}

#[allow(dead_code)]
struct Setup<'a> {
    env: Env,
    client: StateChannelContractClient<'a>,
    patient: Address,
    provider: Address,
    patient_party: Party,
    provider_party: Party,
    channel_id: u64,
}

impl<'a> Setup<'a> {
    fn open_another(&self) -> u64 {
        self.client.open_channel(
            &Address::generate(&self.env),
            &Address::generate(&self.env),
            &1_000,
            &self.patient_party.public(&self.env),
            &self.provider_party.public(&self.env),
        )
    }

    fn sig(&self, party: &Party, channel_id: u64, op: u8, value: u64, nonce: u64) -> BytesN<64> {
        party.sign_for(&self.env, &self.client, channel_id, op, value, nonce)
    }
}

/// Register a fresh contract and open a 1_000-capacity channel between two
/// parties holding real Ed25519 keys.
fn setup_channel<'a>(env: &Env) -> Setup<'a> {
    env.mock_all_auths();

    let admin = Address::generate(env);
    let vision_records = env.register(SignatureTestVisionRecords, ());
    let patient = Address::generate(env);
    let provider = Address::generate(env);

    let contract_id = env.register(StateChannelContract, ());
    let client = StateChannelContractClient::new(env, &contract_id);
    client.initialize(&admin, &vision_records);

    let patient_party = Party::new(11);
    let provider_party = Party::new(22);
    let channel_id = client.open_channel(
        &patient,
        &provider,
        &1_000,
        &patient_party.public(env),
        &provider_party.public(env),
    );
    Setup {
        env: env.clone(),
        client,
        patient,
        provider,
        patient_party,
        provider_party,
        channel_id,
    }
}

/// A party that supplies no signature/auth must not be able to close a
/// unilaterally-disputed channel. `require_auth` is the on-chain signature
/// check for the closer address.
#[test]
fn test_missing_signature_cannot_close_channel() {
    let env = Env::default();
    let s = setup_channel(&env);

    // Drop the mocked authorization so the call arrives unsigned.
    env.set_auths(&[]);
    let result = s.client.try_unilateral_close(&s.channel_id, &s.patient);
    assert!(
        result.is_err(),
        "close without the closer's signature/auth must fail"
    );
}

/// Only a channel participant may close it.
#[test]
fn test_wrong_party_signature_cannot_close_channel() {
    let env = Env::default();
    let s = setup_channel(&env);
    let outsider = Address::generate(&env);

    assert_eq!(
        s.client.try_unilateral_close(&s.channel_id, &outsider),
        Err(Ok(CommonError::AccessDenied))
    );
}

/// A previously accepted state must not be accepted again. The fraud-proof
/// path enforces `nonce > channel.nonce`, and a rejected replay leaves the
/// channel untouched.
///
/// The replay is not penalized: Soroban rolls back every storage write of a
/// call that returns an error, so the penalty this test used to expect could
/// never persist alongside `Err(InvalidNonce)`.
#[test]
fn test_replayed_state_signature_is_rejected_and_penalized() {
    let env = Env::default();
    let s = setup_channel(&env);
    s.client.unilateral_close(&s.channel_id, &s.patient);

    let sig = s.sig(&s.patient_party, s.channel_id, OP_STATE, 600, 5);
    s.client.submit_fraud_proof(&s.channel_id, &5, &600, &sig);

    // Replay the exact same signed state, then an older one.
    assert_eq!(
        s.client.try_submit_fraud_proof(&s.channel_id, &5, &600, &sig),
        Err(Ok(CommonError::InvalidNonce))
    );
    assert_eq!(
        client.try_submit_fraud_proof(&channel_id, &4, &900, &sig),
        Err(Ok(CommonError::InvalidNonce))
    );
    assert_eq!(client.get_fraud_penalty(&channel_id), 0);

    // The accepted state still stands: a fresh nonce must beat 5, not 4.
    assert_eq!(
        client.try_submit_fraud_proof(&channel_id, &5, &100, &sig),
        Err(Ok(CommonError::InvalidNonce))
    );
    client.submit_fraud_proof(&channel_id, &6, &700, &sig);
    assert_eq!(s.client.get_fraud_penalty(&s.channel_id), 100); // 10% of 1_000
}

/// Nonces for channel updates must be strictly monotonic.
#[test]
fn test_state_update_nonce_monotonicity() {
    let env = Env::default();
    let s = setup_channel(&env);
    s.client.unilateral_close(&s.channel_id, &s.patient);

    let at = |value: u64, nonce: u64| s.sig(&s.patient_party, s.channel_id, OP_STATE, value, nonce);

    // The channel starts at nonce 0, so nonce 0 is stale.
    assert_eq!(
        s.client.try_submit_fraud_proof(&s.channel_id, &0, &100, &at(100, 0)),
        Err(Ok(CommonError::InvalidNonce))
    );

    s.client.submit_fraud_proof(&s.channel_id, &1, &100, &at(100, 1));

    // Equal and older nonces are rejected as replays.
    assert_eq!(
        s.client.try_submit_fraud_proof(&s.channel_id, &1, &150, &at(150, 1)),
        Err(Ok(CommonError::InvalidNonce))
    );
    assert_eq!(
        s.client.try_submit_fraud_proof(&s.channel_id, &0, &150, &at(150, 0)),
        Err(Ok(CommonError::InvalidNonce))
    );

    // A newer nonce is accepted.
    s.client.submit_fraud_proof(&s.channel_id, &2, &200, &at(200, 2));
}

/// Dispute evidence must be signed by the party that started the close.
#[test]
fn test_fraud_proof_with_wrong_or_forged_signature_is_rejected() {
    let env = Env::default();
    let s = setup_channel(&env);
    s.client.unilateral_close(&s.channel_id, &s.patient);

    // Signed by the provider, not the closer.
    let by_provider = s.sig(&s.provider_party, s.channel_id, OP_STATE, 600, 3);
    assert!(s
        .client
        .try_submit_fraud_proof(&s.channel_id, &3, &600, &by_provider)
        .is_err());

    // Zeroed signature.
    let zero = BytesN::from_array(&env, &[0u8; 64]);
    assert!(s
        .client
        .try_submit_fraud_proof(&s.channel_id, &3, &600, &zero)
        .is_err());

    // Signature over a different balance.
    let other_balance = s.sig(&s.patient_party, s.channel_id, OP_STATE, 100, 3);
    assert!(s
        .client
        .try_submit_fraud_proof(&s.channel_id, &3, &600, &other_balance)
        .is_err());
}

/// A cooperative close needs a valid signature from both parties.
#[test]
fn test_cooperative_close_with_both_signatures_settles() {
    let env = Env::default();
    let s = setup_channel(&env);

    let patient_sig = s.sig(&s.patient_party, s.channel_id, OP_CLOSE, 400, 1);
    let provider_sig = s.sig(&s.provider_party, s.channel_id, OP_CLOSE, 400, 1);
    s.client
        .cooperative_close(&s.channel_id, &400, &1, &patient_sig, &provider_sig);
}

#[test]
fn test_cooperative_close_rejects_missing_forged_and_one_sided_signatures() {
    let env = Env::default();
    let s = setup_channel(&env);
    let zero = BytesN::from_array(&env, &[0u8; 64]);
    let patient_sig = s.sig(&s.patient_party, s.channel_id, OP_CLOSE, 400, 1);
    let provider_sig = s.sig(&s.provider_party, s.channel_id, OP_CLOSE, 400, 1);

    // The formerly accepted unsigned close.
    assert!(s
        .client
        .try_cooperative_close(&s.channel_id, &400, &1, &zero, &zero)
        .is_err());
    // One party signed, the other did not.
    assert!(s
        .client
        .try_cooperative_close(&s.channel_id, &400, &1, &patient_sig, &zero)
        .is_err());
    assert!(s
        .client
        .try_cooperative_close(&s.channel_id, &400, &1, &zero, &provider_sig)
        .is_err());
    // The patient signed for both sides.
    assert!(s
        .client
        .try_cooperative_close(&s.channel_id, &400, &1, &patient_sig, &patient_sig)
        .is_err());
    // Signatures are swapped.
    assert!(s
        .client
        .try_cooperative_close(&s.channel_id, &400, &1, &provider_sig, &patient_sig)
        .is_err());
}

#[test]
fn test_cooperative_close_rejects_tampered_value_and_nonce() {
    let env = Env::default();
    let s = setup_channel(&env);
    let patient_sig = s.sig(&s.patient_party, s.channel_id, OP_CLOSE, 400, 1);
    let provider_sig = s.sig(&s.provider_party, s.channel_id, OP_CLOSE, 400, 1);

    // Signed for 400 but submitted with a different balance or nonce.
    assert!(s
        .client
        .try_cooperative_close(&s.channel_id, &900, &1, &patient_sig, &provider_sig)
        .is_err());
    assert!(s
        .client
        .try_cooperative_close(&s.channel_id, &400, &2, &patient_sig, &provider_sig)
        .is_err());
}

/// Signatures bind the channel: valid signatures for one channel cannot close another.
#[test]
fn test_signatures_cannot_be_replayed_on_another_channel() {
    let env = Env::default();
    let s = setup_channel(&env);
    let other = s.open_another();

    let patient_sig = s.sig(&s.patient_party, s.channel_id, OP_CLOSE, 400, 1);
    let provider_sig = s.sig(&s.provider_party, s.channel_id, OP_CLOSE, 400, 1);

    assert!(s
        .client
        .try_cooperative_close(&other, &400, &1, &patient_sig, &provider_sig)
        .is_err());
    s.client
        .cooperative_close(&s.channel_id, &400, &1, &patient_sig, &provider_sig);
}

/// A close must carry a newer nonce than the channel's current one.
#[test]
fn test_cooperative_close_rejects_stale_nonce() {
    let env = Env::default();
    let s = setup_channel(&env);

    // A rebalance moves the channel to nonce 1.
    let rp = s.sig(&s.patient_party, s.channel_id, OP_REBALANCE, 2_000, 1);
    let rv = s.sig(&s.provider_party, s.channel_id, OP_REBALANCE, 2_000, 1);
    s.client.rebalance(&s.channel_id, &2_000, &rp, &rv);

    let patient_sig = s.sig(&s.patient_party, s.channel_id, OP_CLOSE, 100, 1);
    let provider_sig = s.sig(&s.provider_party, s.channel_id, OP_CLOSE, 100, 1);
    assert_eq!(
        s.client
            .try_cooperative_close(&s.channel_id, &100, &1, &patient_sig, &provider_sig),
        Err(Ok(CommonError::InvalidNonce))
    );
    assert_eq!(
        s.client
            .try_cooperative_close(&s.channel_id, &100, &0, &patient_sig, &provider_sig),
        Err(Ok(CommonError::InvalidNonce))
    );
}

#[test]
fn test_rebalance_requires_both_signatures_and_cannot_be_replayed() {
    let env = Env::default();
    let s = setup_channel(&env);
    let zero = BytesN::from_array(&env, &[0u8; 64]);

    let rp = s.sig(&s.patient_party, s.channel_id, OP_REBALANCE, 2_000, 1);
    let rv = s.sig(&s.provider_party, s.channel_id, OP_REBALANCE, 2_000, 1);

    assert!(s.client.try_rebalance(&s.channel_id, &2_000, &zero, &zero).is_err());
    assert!(s.client.try_rebalance(&s.channel_id, &2_000, &rp, &zero).is_err());
    // Signed for 2_000 but a different capacity is submitted.
    assert!(s.client.try_rebalance(&s.channel_id, &5_000, &rp, &rv).is_err());

    s.client.rebalance(&s.channel_id, &2_000, &rp, &rv);

    // The same signatures are stale now: the channel expects nonce 2.
    assert!(s.client.try_rebalance(&s.channel_id, &2_000, &rp, &rv).is_err());
}

// ── Multi-hop HTLC atomic settlement (issue #605) ────────────────────────────

#[test]
fn test_two_hop_htlc_settles_atomically() {
    use soroban_sdk::testutils::Ledger;
    use soroban_sdk::Bytes;

    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);

    let admin = Address::generate(&env);
    let vision_records = env.register(SignatureTestVisionRecords, ());
    let contract_id = env.register(StateChannelContract, ());
    let client = StateChannelContractClient::new(&env, &contract_id);
    client.initialize(&admin, &vision_records);

    let patient = Address::generate(&env);
    let intermediary = Address::generate(&env);
    let provider = Address::generate(&env);

    let p_key = Party::new(1).public(&env);
    let i_key = Party::new(2).public(&env);
    let v_key = Party::new(3).public(&env);

    // Hop 1: patient -> intermediary, Hop 2: intermediary -> provider.
    let hop1 = client.open_multi_hop(&patient, &intermediary, &intermediary, &1_000, &p_key, &i_key);
    let hop2 = client.open_multi_hop(&intermediary, &provider, &intermediary, &1_000, &i_key, &v_key);

    let preimage = Bytes::from_slice(&env, b"retinax-htlc-secret-preimage");
    let hash_lock: BytesN<32> = env.crypto().sha256(&preimage).into();

    // Hop 1 timelock (2_000) > Hop 2 timelock (1_500) protects the intermediary.
    client.lock_htlc(&hop1, &300, &hash_lock, &2_000);
    client.lock_htlc(&hop2, &290, &hash_lock, &1_500);
    assert_eq!(client.get_locked_amount(&hop1), 300);
    assert_eq!(client.get_locked_amount(&hop2), 290);

    // Wrong preimage must fail without settling either hop.
    let bad_preimage = Bytes::from_slice(&env, b"wrong-secret");
    assert_eq!(
        client.try_settle_two_hop(&hop1, &hop2, &hash_lock, &bad_preimage),
        Err(Ok(CommonError::InvalidSignature))
    );
    assert_eq!(client.get_channel(&hop1).unwrap().balance, 0);
    assert_eq!(client.get_channel(&hop2).unwrap().balance, 0);

    // Valid preimage settles both hops atomically.
    client.settle_two_hop(&hop1, &hop2, &hash_lock, &preimage);
    assert_eq!(client.get_channel(&hop1).unwrap().balance, 300);
    assert_eq!(client.get_channel(&hop2).unwrap().balance, 290);
    assert_eq!(client.get_channel(&hop1).unwrap().nonce, 1);
    assert_eq!(client.get_channel(&hop2).unwrap().nonce, 1);
    assert_eq!(client.get_locked_amount(&hop1), 0);
    assert_eq!(client.get_locked_amount(&hop2), 0);
    assert_eq!(
        client.get_htlc(&hop1, &hash_lock).unwrap().status,
        channel::HtlcStatus::Claimed
    );
    assert_eq!(
        client.get_htlc(&hop2, &hash_lock).unwrap().status,
        channel::HtlcStatus::Claimed
    );

    // Replaying settlement fails.
    assert_eq!(
        client.try_settle_two_hop(&hop1, &hop2, &hash_lock, &preimage),
        Err(Ok(CommonError::AlreadySettled))
    );
}

#[test]
fn test_two_hop_htlc_rejects_unsafe_timelock_and_refunds_after_expiry() {
    use soroban_sdk::testutils::Ledger;
    use soroban_sdk::Bytes;

    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);

    let admin = Address::generate(&env);
    let vision_records = env.register(SignatureTestVisionRecords, ());
    let contract_id = env.register(StateChannelContract, ());
    let client = StateChannelContractClient::new(&env, &contract_id);
    client.initialize(&admin, &vision_records);

    let patient = Address::generate(&env);
    let intermediary = Address::generate(&env);
    let provider = Address::generate(&env);
    let p_key = Party::new(4).public(&env);
    let i_key = Party::new(5).public(&env);
    let v_key = Party::new(6).public(&env);

    let hop1 = client.open_multi_hop(&patient, &intermediary, &intermediary, &500, &p_key, &i_key);
    let hop2 = client.open_multi_hop(&intermediary, &provider, &intermediary, &500, &i_key, &v_key);

    let preimage = Bytes::from_slice(&env, b"expiry-secret");
    let hash_lock: BytesN<32> = env.crypto().sha256(&preimage).into();

    // Unsafe timelock ordering (in_timelock <= out_timelock) must be rejected.
    client.lock_htlc(&hop1, &200, &hash_lock, &1_500);
    client.lock_htlc(&hop2, &200, &hash_lock, &1_500);
    assert_eq!(
        client.try_settle_two_hop(&hop1, &hop2, &hash_lock, &preimage),
        Err(Ok(CommonError::InvalidInput))
    );

    // Refund before expiry fails.
    assert_eq!(
        client.try_refund_htlc(&hop1, &hash_lock),
        Err(Ok(CommonError::ChallengePeriodActive))
    );

    // Refund after expiry releases locked liquidity.
    env.ledger().set_timestamp(1_500);
    client.refund_htlc(&hop1, &hash_lock);
    client.refund_htlc(&hop2, &hash_lock);
    assert_eq!(client.get_locked_amount(&hop1), 0);
    assert_eq!(client.get_locked_amount(&hop2), 0);
    assert_eq!(
        client.get_htlc(&hop1, &hash_lock).unwrap().status,
        channel::HtlcStatus::Refunded
    );
}
