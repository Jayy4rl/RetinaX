#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects
)]
#![cfg(test)]

use identity::recovery::RecoveryError;
use identity::{IdentityContract, IdentityContractClient};
use key_manager::{
    ContractError, KeyManagerContract, KeyManagerContractClient, KeyPolicy, KeyType,
};
use soroban_sdk::{testutils::Address as _, testutils::Ledger, Address, BytesN, Env, String, Vec};
use vault::{sss, VaultContract, VaultContractClient, VaultError, VaultShare};

const IDENTITY_COOLDOWN: u64 = 172_800; // 48 hours
const KEY_COOLDOWN: u64 = 86_400; // 24 hours

/// A patient loses a device and recovers identity, then keys, then vault access.
#[test]
fn lost_device_recovery_across_identity_keys_and_vault() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);

    let identity_id = env.register(IdentityContract, ());
    let identity = IdentityContractClient::new(&env, &identity_id);
    let key_manager_id = env.register(KeyManagerContract, ());
    let keys = KeyManagerContractClient::new(&env, &key_manager_id);
    let vault_id = env.register(VaultContract, ());
    let vault = VaultContractClient::new(&env, &vault_id);

    let owner = Address::generate(&env);
    let new_owner = Address::generate(&env);
    let admin = Address::generate(&env);
    identity.initialize(&owner);
    keys.initialize(&admin, &identity_id);
    vault.initialize(&admin, &identity_id);

    let guardians = [
        Address::generate(&env),
        Address::generate(&env),
        Address::generate(&env),
    ];
    for guardian in guardians.iter() {
        identity.add_guardian(&owner, guardian);
    }
    identity.set_recovery_threshold(&owner, &2);

    // Vault: 2-of-3 shares of a seed, one per guardian.
    let seed_bytes = [7u8; 32];
    let seed = BytesN::from_array(&env, &seed_bytes);
    vault.configure_vault(
        &owner,
        &2,
        &3,
        &2,
        &3600,
        &String::from_str(&env, "vault-ref"),
        &seed,
        &None,
    );

    // Key owned by the patient.
    let policy = KeyPolicy {
        max_uses: 0,
        not_before: 0,
        not_after: 0,
        max_age: 0,
        allowed_ops: Vec::new(&env),
    };
    let key_id = keys.create_master_key(
        &owner,
        &KeyType::Encryption,
        &policy,
        &0u64,
        &BytesN::from_array(&env, &[15u8; 32]),
    );

    // 1. Identity: two guardians move the identity to the new address.
    let identity_started = env.ledger().timestamp();
    identity.initiate_recovery(&guardians[0], &owner, &new_owner);
    identity.approve_recovery(&guardians[1], &owner);

    env.ledger()
        .set_timestamp(identity_started + IDENTITY_COOLDOWN - 1);
    assert_eq!(
        identity.try_execute_recovery(&new_owner, &owner),
        Err(Ok(RecoveryError::CooldownNotExpired))
    );

    env.ledger()
        .set_timestamp(identity_started + IDENTITY_COOLDOWN);
    assert_eq!(identity.execute_recovery(&new_owner, &owner), new_owner);
    assert!(identity.is_owner_active(&new_owner));
    assert!(!identity.is_owner_active(&owner));
    assert_eq!(identity.get_guardians(&new_owner).len(), 3);

    // 2. Keys: guardians rotate the key, after its own cooldown.
    let new_key = BytesN::from_array(&env, &[16u8; 32]);
    let key_started = env.ledger().timestamp();
    keys.initiate_recovery(&guardians[0], &key_id, &new_key);
    keys.approve_recovery(&guardians[1], &key_id);

    env.ledger().set_timestamp(key_started + KEY_COOLDOWN - 1);
    assert_eq!(
        keys.try_execute_recovery(&owner, &key_id),
        Err(Ok(ContractError::CooldownNotExpired))
    );

    env.ledger().set_timestamp(key_started + KEY_COOLDOWN);
    assert_eq!(keys.execute_recovery(&owner, &key_id), 2);
    assert_eq!(
        keys.get_key_version(&key_id, &2).unwrap().key_bytes,
        new_key
    );

    // 3. Vault: the new owner reconstructs the seed from threshold guardian shares.
    let split = sss::split(
        seed_bytes,
        2,
        3,
        env.crypto().sha256(&seed.clone().into()).to_array(),
    );
    let share = |i: usize| VaultShare {
        guardian: guardians[i].clone(),
        x: split[i].x as u32,
        y: BytesN::from_array(&env, &split[i].y),
    };

    let mut one_share = Vec::new(&env);
    one_share.push_back(share(0));
    assert_eq!(
        vault.try_reconstruct_key(&new_owner, &owner, &one_share),
        Err(Ok(VaultError::InsufficientShares))
    );

    let mut two_shares = Vec::new(&env);
    two_shares.push_back(share(0));
    two_shares.push_back(share(2));
    assert_eq!(vault.reconstruct_key(&new_owner, &owner, &two_shares), seed);
}
