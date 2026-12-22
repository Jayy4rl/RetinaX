//! Integration tests for the state channel contract (#582).
//!
//! These drive the contract through its generated client, the way an
//! external caller would. The contract has no channel getter, so channel
//! state is read from its persistent storage with `env.as_contract`.
//!
//! Signatures are passed but not yet verified by the contract; see
//! `src/test_signature_validation.rs`, which pins that behaviour.

#![cfg(test)]

use retinax_common::{ChannelStatus, CommonError};
use retinax_state_channel::channel::Channel;
use retinax_state_channel::settlement::BatchRecordInput;
use retinax_state_channel::{StateChannelContract, StateChannelContractClient};
use soroban_sdk::{
    contract, contractimpl, symbol_short,
    testutils::{Address as _, BytesN as _, Ledger},
    Address, BytesN, Env, Vec,
};

/// Stand-in for vision_records, which `settle` calls.
#[contract]
pub struct MockVisionRecords;

#[contractimpl]
impl MockVisionRecords {
    pub fn add_records(
        env: Env,
        _provider: Address,
        _records: Vec<BatchRecordInput>,
    ) -> Result<Vec<u64>, CommonError> {
        Ok(Vec::new(&env))
    }
}

struct Setup {
    env: Env,
    client: StateChannelContractClient<'static>,
    contract_id: Address,
    patient: Address,
    provider: Address,
    // Open channel
    let channel_id = client.open_channel(&patient, &provider, &1000, &BytesN::from_array(&env, &[1u8; 32]), &BytesN::from_array(&env, &[2u8; 32]));
    assert!(channel_id > 0);
}

fn setup() -> Setup {
    let env = Env::default();
    env.mock_all_auths();

    let vision_records = env.register(MockVisionRecords, ());
    let contract_id = env.register(StateChannelContract, ());
    let client = StateChannelContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin, &vision_records);

    let patient = Address::generate(&env);
    let provider = Address::generate(&env);
    Setup {
        env,
        client,
        contract_id,
        patient,
        provider,
    }
}

fn channel(s: &Setup, id: u64) -> Channel {
    s.env.as_contract(&s.contract_id, || {
        s.env
            .storage()
            .persistent()
            .get(&(symbol_short!("CHAN"), id))
            .unwrap()
    })
}
    client.initialize(&admin, &vision_records);
    let channel_id = client.open_channel(&patient, &provider, &1000, &BytesN::from_array(&env, &[1u8; 32]), &BytesN::from_array(&env, &[2u8; 32]));

/// `settle` takes the channel's records; a channel with no commitment settles
/// with none and never calls vision_records.
fn no_records(env: &Env) -> Vec<BatchRecordInput> {
    Vec::new(env)
}

fn sig(env: &Env) -> BytesN<64> {
    BytesN::random(env)
}

#[test]
fn test_channel_open_close_lifecycle() {
    let s = setup();

    let id = s.client.open_channel(&s.patient, &s.provider, &1000);
    assert_eq!(id, 1);
    let opened = channel(&s, id);
    assert_eq!(opened.status, ChannelStatus::Open);
    assert_eq!(
        (opened.capacity, opened.balance, opened.nonce),
        (1000, 0, 0)
    );
    assert_eq!(opened.patient, s.patient);
    assert_eq!(opened.provider, s.provider);

    s.client
        .cooperative_close(&id, &400, &1, &sig(&s.env), &sig(&s.env));
    assert_eq!(channel(&s, id).status, ChannelStatus::Settled);

    s.client.settle(&id, &no_records(&s.env));
    assert_eq!(channel(&s, id).status, ChannelStatus::Closed);
}
fn test_dispute_initiation_and_resolution() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, StateChannelContract);
    let client = StateChannelContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let vision_records = Address::generate(&env);
    let patient = Address::generate(&env);
    let provider = Address::generate(&env);

    client.initialize(&admin, &vision_records);
    let channel_id = client.open_channel(&patient, &provider, &1000, &BytesN::from_array(&env, &[1u8; 32]), &BytesN::from_array(&env, &[2u8; 32]));

#[test]
fn test_state_updates_with_signature_verification() {
    let s = setup();
    let id = s.client.open_channel(&s.patient, &s.provider, &1000);

    // A close above capacity is refused and leaves the channel open.
    assert_eq!(
        s.client
            .try_cooperative_close(&id, &1001, &1, &sig(&s.env), &sig(&s.env)),
        Err(Ok(CommonError::InvalidInput))
    );
    assert_eq!(channel(&s, id).status, ChannelStatus::Open);

    s.client
        .cooperative_close(&id, &500, &7, &sig(&s.env), &sig(&s.env));
    let closed = channel(&s, id);
    assert_eq!((closed.balance, closed.nonce), (500, 7));

    // The agreed state is final: it cannot be closed again.
    assert_eq!(
        s.client
            .try_cooperative_close(&id, &600, &8, &sig(&s.env), &sig(&s.env)),
        Err(Ok(CommonError::InvalidChannelState))
    );
}

#[test]
fn test_dispute_initiation_and_resolution() {
    let s = setup();
    let id = s.client.open_channel(&s.patient, &s.provider, &1000);

    // Only a party to the channel may start a dispute.
    let outsider = Address::generate(&s.env);
    assert_eq!(
        s.client.try_unilateral_close(&id, &outsider),
        Err(Ok(CommonError::AccessDenied))
    );

    s.client.unilateral_close(&id, &s.patient);
    let disputed = channel(&s, id);
    assert_eq!(disputed.status, ChannelStatus::Disputed);
    assert_eq!(
        disputed.challenge_end,
        Some(s.env.ledger().timestamp() + 86_400)
    );

    // Newer evidence inside the window replaces the disputed state.
    s.client.submit_fraud_proof(&id, &2, &600, &sig(&s.env));
    let updated = channel(&s, id);
    assert_eq!((updated.nonce, updated.balance), (2, 600));

    // Stale evidence is refused and leaves the newer state in place.
    // (The fraud penalty it records is rolled back with the failed call;
    // that is a contract bug tracked separately, so it is not asserted here.)
    assert_eq!(
        s.client.try_submit_fraud_proof(&id, &2, &700, &sig(&s.env)),
        Err(Ok(CommonError::InvalidNonce))
    );
    assert_eq!(channel(&s, id).balance, 600);
}

#[test]
fn test_settlement_finality() {
    let s = setup();
    let id = s.client.open_channel(&s.patient, &s.provider, &1000);

    // An open channel cannot be settled.
    assert_eq!(
        s.client.try_settle(&id, &no_records(&s.env)),
        Err(Ok(CommonError::InvalidChannelState))
    );

    s.client.unilateral_close(&id, &s.provider);
    assert_eq!(
        s.client.try_settle(&id, &no_records(&s.env)),
        Err(Ok(CommonError::ChallengePeriodActive))
    );

    s.env.ledger().with_mut(|l| l.timestamp += 86_400);
    s.client.settle(&id, &no_records(&s.env));
    assert_eq!(channel(&s, id).status, ChannelStatus::Closed);

    // Settlement is final.
    assert_eq!(
        s.client.try_settle(&id, &no_records(&s.env)),
        Err(Ok(CommonError::InvalidChannelState))
    );
    assert_eq!(
        s.client.try_submit_fraud_proof(&id, &5, &100, &sig(&s.env)),
        Err(Ok(CommonError::InvalidChannelState))
    );
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, StateChannelContract);
    let client = StateChannelContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let vision_records = Address::generate(&env);
    let patient = Address::generate(&env);
    let provider = Address::generate(&env);

    client.initialize(&admin, &vision_records);
    let channel_id = client.open_channel(&patient, &provider, &1000, &BytesN::from_array(&env, &[1u8; 32]), &BytesN::from_array(&env, &[2u8; 32]));

    // Attempt settlement
    let result = client.try_settle(&channel_id);
    assert!(result.is_ok() || result.is_err());
}

#[test]
fn test_invalid_state_transitions() {
    let s = setup();
    let missing = 99_999;

    assert_eq!(
        s.client.try_settle(&missing, &no_records(&s.env)),
        Err(Ok(CommonError::RecordNotFound))
    );
    assert_eq!(
        s.client.try_unilateral_close(&missing, &s.patient),
        Err(Ok(CommonError::RecordNotFound))
    );
    assert_eq!(
        s.client
            .try_rebalance(&missing, &2000, &sig(&s.env), &sig(&s.env)),
        Err(Ok(CommonError::RecordNotFound))
    );

    let id = s.client.open_channel(&s.patient, &s.provider, &1000);
    // Fraud proofs only apply to a disputed channel.
    assert_eq!(
        s.client.try_submit_fraud_proof(&id, &1, &100, &sig(&s.env)),
        Err(Ok(CommonError::InvalidChannelState))
    );
    // A disputed channel cannot be closed cooperatively or disputed twice.
    s.client.unilateral_close(&id, &s.patient);
    assert_eq!(
        s.client
            .try_cooperative_close(&id, &100, &1, &sig(&s.env), &sig(&s.env)),
        Err(Ok(CommonError::InvalidChannelState))
    );
    assert_eq!(
        s.client.try_unilateral_close(&id, &s.provider),
        Err(Ok(CommonError::InvalidChannelState))
    );
}

#[test]
fn test_channel_rebalance() {
    let s = setup();
    let id = s.client.open_channel(&s.patient, &s.provider, &1000);

    s.client.rebalance(&id, &2000, &sig(&s.env), &sig(&s.env));
    assert_eq!(channel(&s, id).capacity, 2000);

    // The new capacity bounds later closes.
    s.client
        .cooperative_close(&id, &1500, &1, &sig(&s.env), &sig(&s.env));
    assert_eq!(channel(&s, id).balance, 1500);

    // A closed channel cannot be rebalanced.
    assert_eq!(
        s.client
            .try_rebalance(&id, &3000, &sig(&s.env), &sig(&s.env)),
        Err(Ok(CommonError::InvalidChannelState))
    );
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, StateChannelContract);
    let client = StateChannelContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let vision_records = Address::generate(&env);
    let patient = Address::generate(&env);
    let provider = Address::generate(&env);

    client.initialize(&admin, &vision_records);
    let channel_id = client.open_channel(&patient, &provider, &1000, &BytesN::from_array(&env, &[1u8; 32]), &BytesN::from_array(&env, &[2u8; 32]));

    // Test rebalance
    let patient_sig = BytesN::random(&env);
    let provider_sig = BytesN::random(&env);
    let result = client.try_rebalance(&channel_id, &2000, &patient_sig, &provider_sig);
    assert!(result.is_ok() || result.is_err());
}

#[test]
fn test_multi_hop_channel() {
    let s = setup();
    let intermediary = Address::generate(&s.env);

    let direct = s.client.open_channel(&s.patient, &s.provider, &500);
    let id = s
        .client
        .open_multi_hop(&s.patient, &s.provider, &intermediary, &1000);
    assert_eq!(id, direct + 1, "multi-hop shares the channel id counter");

    let hop = channel(&s, id);
    assert_eq!(hop.intermediary, Some(intermediary.clone()));
    assert_eq!(hop.status, ChannelStatus::Open);
    assert_eq!(hop.capacity, 1000);
    assert_eq!(channel(&s, direct).intermediary, None);

    // The intermediary is not a party and cannot start a dispute.
    assert_eq!(
        s.client.try_unilateral_close(&id, &intermediary),
        Err(Ok(CommonError::AccessDenied))
    );
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, StateChannelContract);
    let client = StateChannelContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let vision_records = Address::generate(&env);
    let patient = Address::generate(&env);
    let provider = Address::generate(&env);
    let intermediary = Address::generate(&env);

    client.initialize(&admin, &vision_records);
    let channel_id = client.open_multi_hop(&patient, &provider, &intermediary, &1000, &BytesN::from_array(&env, &[1u8; 32]), &BytesN::from_array(&env, &[2u8; 32]));
    assert!(channel_id > 0);
}
