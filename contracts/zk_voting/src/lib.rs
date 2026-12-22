#![no_std]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects
)]

pub mod ballot;
pub mod merkle;

use ballot::{BallotId, BallotMeta, DataKey, OptionIndex, VoteError, DEFAULT_BALLOT_ID};
use soroban_sdk::{
    contract, contractimpl, contracttype, panic_with_error, Address, BytesN, Env, Vec,
};
use zk_verifier::{Bn254Verifier, Proof, VerificationKey, ZkVerifier};

#[contracttype]
#[derive(Clone, Debug)]
pub struct BallotResults {
    pub option_count: u32,
    pub tallies: Vec<u64>,
    pub closed: bool,
}

#[contract]
pub struct ZkVoting;

#[contractimpl]
impl ZkVoting {
    /// Initialise the default ballot (ID `0`) with an unbounded time window.
    /// Kept for compatibility with single-ballot callers; prefer [`Self::create_ballot`]
    /// to run multiple concurrent ballots in one deployment.
    ///
    /// - `admin`        : address that manages the ballot
    /// - `option_count` : number of vote options (>= 2)
    ///
    /// Complexity: O(1) time and O(1) storage writes (tallies default to 0 lazily).
    pub fn initialize(env: Env, admin: Address, option_count: u32) {
        assert!(
            !env.storage()
                .persistent()
                .has(&DataKey::Ballot(DEFAULT_BALLOT_ID)),
            "already initialised"
        );
        assert!(option_count >= 2, "need at least 2 options");

        admin.require_auth();
        let meta = BallotMeta {
            admin,
            option_count,
            open_time: 0,
            close_time: u64::MAX,
            closed: false,
        };
        env.storage()
            .persistent()
            .set(&DataKey::Ballot(DEFAULT_BALLOT_ID), &meta);
        if !env.storage().instance().has(&DataKey::NextBallotId) {
            env.storage()
                .instance()
                .set(&DataKey::NextBallotId, &1u64);
        }
    }

    /// Create a new independent ballot with its own admin, options, time window,
    /// Merkle root, verification key, nullifier set, and tallies.
    ///
    /// Voting is open during the half-open interval `[open_time, close_time)`.
    /// Complexity: O(1) time and O(1) storage writes.
    pub fn create_ballot(
        env: Env,
        admin: Address,
        option_count: u32,
        open_time: u64,
        close_time: u64,
    ) -> Result<BallotId, VoteError> {
        admin.require_auth();
        if option_count < 2 {
            return Err(VoteError::InvalidOption);
        }
        if close_time <= open_time {
            return Err(VoteError::InvalidTimeWindow);
        }

        let ballot_id: BallotId = env
            .storage()
            .instance()
            .get(&DataKey::NextBallotId)
            .unwrap_or(1);
        let next_id = ballot_id
            .checked_add(1)
            .ok_or(VoteError::InvalidTimeWindow)?;
        env.storage()
            .instance()
            .set(&DataKey::NextBallotId, &next_id);

        let meta = BallotMeta {
            admin,
            option_count,
            open_time,
            close_time,
            closed: false,
        };
        env.storage()
            .persistent()
            .set(&DataKey::Ballot(ballot_id), &meta);

        Ok(ballot_id)
    }

    /// Return metadata for `ballot_id`.
    pub fn get_ballot(env: Env, ballot_id: BallotId) -> Result<BallotMeta, VoteError> {
        Self::load_ballot(&env, ballot_id)
    }

    /// Set the Merkle root defining eligible voters for `ballot_id`. Ballot admin only.
    /// Permitted before `open_time` so scheduled ballots can be configured in advance,
    /// and rejected once closed or at/after `close_time`.
    pub fn set_ballot_merkle_root(
        env: Env,
        ballot_id: BallotId,
        caller: Address,
        root: BytesN<32>,
    ) -> Result<(), VoteError> {
        caller.require_auth();
        let meta = Self::load_ballot(&env, ballot_id)?;
        Self::check_admin(&meta, &caller)?;
        if meta.closed || env.ledger().timestamp() >= meta.close_time {
            return Err(VoteError::BallotNotOpen);
        }
        env.storage()
            .persistent()
            .set(&DataKey::MerkleRoot(ballot_id), &root);
        Ok(())
    }

    /// Set the Groth16 verification key for `ballot_id`. Ballot admin only.
    pub fn set_ballot_verification_key(
        env: Env,
        ballot_id: BallotId,
        caller: Address,
        vk: VerificationKey,
    ) -> Result<(), VoteError> {
        caller.require_auth();
        let meta = Self::load_ballot(&env, ballot_id)?;
        Self::check_admin(&meta, &caller)?;
        env.storage()
            .persistent()
            .set(&DataKey::VerificationKey(ballot_id), &vk);
        Ok(())
    }

    /// Return the verification key configured for `ballot_id`.
    pub fn get_ballot_verification_key(env: Env, ballot_id: BallotId) -> Option<VerificationKey> {
        env.storage()
            .persistent()
            .get(&DataKey::VerificationKey(ballot_id))
    }

    /// Close `ballot_id` early. No further votes are accepted after this.
    pub fn close_ballot_by_id(
        env: Env,
        ballot_id: BallotId,
        caller: Address,
    ) -> Result<(), VoteError> {
        caller.require_auth();
        let mut meta = Self::load_ballot(&env, ballot_id)?;
        Self::check_admin(&meta, &caller)?;
        meta.closed = true;
        env.storage()
            .persistent()
            .set(&DataKey::Ballot(ballot_id), &meta);
        Ok(())
    }

    /// Cast an anonymous vote on `ballot_id`.
    /// Nullifiers are scoped per `(ballot_id, nullifier)`, so spending a nullifier
    /// on one ballot never prevents using the same tag on a different ballot.
    ///
    /// Complexity: O(1) storage reads/writes plus ZK proof verification cost.
    pub fn cast_vote_on_ballot(
        env: Env,
        ballot_id: BallotId,
        nullifier: BytesN<32>,
        option_index: OptionIndex,
        proof: Proof,
        public_inputs: Vec<BytesN<32>>,
    ) -> Result<(), VoteError> {
        // 1. Ballot must exist and be within its active voting window
        let meta = Self::load_ballot(&env, ballot_id)?;
        let now = env.ledger().timestamp();
        if meta.closed || now < meta.open_time || now >= meta.close_time {
            return Err(VoteError::BallotNotOpen);
        }

        // 2. Option must be valid
        if option_index >= meta.option_count {
            return Err(VoteError::InvalidOption);
        }

        // 3. Nullifier must be fresh for this ballot
        let nullifier_key = DataKey::Nullifier(ballot_id, nullifier);
        if env.storage().persistent().has(&nullifier_key) {
            return Err(VoteError::NullifierAlreadyUsed);
        }

        // 4. Merkle root must be set for this ballot
        let _root: BytesN<32> = env
            .storage()
            .persistent()
            .get(&DataKey::MerkleRoot(ballot_id))
            .ok_or(VoteError::MerkleRootNotSet)?;

        // 5. Verify the ZK proof using this ballot's verification key
        let vk: VerificationKey = env
            .storage()
            .persistent()
            .get(&DataKey::VerificationKey(ballot_id))
            .ok_or(VoteError::InvalidProof)?;
        if !Bn254Verifier::verify_proof(&env, &vk, &proof, &public_inputs) {
            return Err(VoteError::InvalidProof);
        }

        // 6. Spend the nullifier (scoped to this ballot)
        env.storage().persistent().set(&nullifier_key, &true);

        // 7. Increment tally for (ballot_id, option_index)
        let tally_key = DataKey::Tally(ballot_id, option_index);
        let current: u64 = env.storage().persistent().get(&tally_key).unwrap_or(0);
        env.storage().persistent().set(&tally_key, &(current + 1));

        Ok(())
    }

    /// Return tallies and closed status for `ballot_id`.
    /// Complexity: O(option_count) time and space.
    pub fn get_ballot_results(env: Env, ballot_id: BallotId) -> Result<BallotResults, VoteError> {
        let meta = Self::load_ballot(&env, ballot_id)?;
        let closed = meta.closed || env.ledger().timestamp() >= meta.close_time;
        let mut tallies: Vec<u64> = Vec::new(&env);
        for i in 0..meta.option_count {
            let t: u64 = env
                .storage()
                .persistent()
                .get(&DataKey::Tally(ballot_id, i))
                .unwrap_or(0);
            tallies.push_back(t);
        }
        Ok(BallotResults {
            option_count: meta.option_count,
            tallies,
            closed,
        })
    }

    /// Check if `nullifier` has been spent on `ballot_id`. O(1).
    pub fn is_ballot_nullifier_used(env: Env, ballot_id: BallotId, nullifier: BytesN<32>) -> bool {
        env.storage()
            .persistent()
            .has(&DataKey::Nullifier(ballot_id, nullifier))
    }

    /// Return the Merkle root configured for `ballot_id`. O(1).
    pub fn get_ballot_merkle_root(env: Env, ballot_id: BallotId) -> Option<BytesN<32>> {
        env.storage()
            .persistent()
            .get(&DataKey::MerkleRoot(ballot_id))
    }

    // ── Legacy single-ballot entry points (delegate to DEFAULT_BALLOT_ID = 0) ──

    /// Set the Merkle root for the default ballot (ID `0`). Admin only.
    pub fn set_merkle_root(env: Env, caller: Address, root: BytesN<32>) {
        if let Err(err) = Self::set_ballot_merkle_root(env.clone(), DEFAULT_BALLOT_ID, caller, root)
        {
            panic_with_error!(&env, err);
        }
    }

    /// Set the Verification key for the default ballot (ID `0`). Admin only.
    pub fn set_verification_key(env: Env, caller: Address, vk: VerificationKey) {
        if let Err(err) =
            Self::set_ballot_verification_key(env.clone(), DEFAULT_BALLOT_ID, caller, vk)
        {
            panic_with_error!(&env, err);
        }
    }

    /// Return the Verification key for the default ballot (ID `0`).
    pub fn get_verification_key(env: Env) -> Option<VerificationKey> {
        Self::get_ballot_verification_key(env, DEFAULT_BALLOT_ID)
    }

    /// Close the default ballot (ID `0`).
    pub fn close_ballot(env: Env, caller: Address) {
        if let Err(err) = Self::close_ballot_by_id(env.clone(), DEFAULT_BALLOT_ID, caller) {
            panic_with_error!(&env, err);
        }
    }

    /// Cast an anonymous vote on the default ballot (ID `0`).
    pub fn cast_vote(
        env: Env,
        nullifier: BytesN<32>,
        option_index: OptionIndex,
        proof: Proof,
        public_inputs: Vec<BytesN<32>>,
    ) -> Result<(), VoteError> {
        Self::cast_vote_on_ballot(
            env,
            DEFAULT_BALLOT_ID,
            nullifier,
            option_index,
            proof,
            public_inputs,
        )
    }

    /// Return tallies for the default ballot (ID `0`).
    pub fn get_results(env: Env) -> BallotResults {
        Self::get_ballot_results(env.clone(), DEFAULT_BALLOT_ID).unwrap_or(BallotResults {
            option_count: 0,
            tallies: Vec::new(&env),
            closed: false,
        })
    }

    /// Check if a nullifier has been spent on the default ballot (ID `0`).
    pub fn is_nullifier_used(env: Env, nullifier: BytesN<32>) -> bool {
        Self::is_ballot_nullifier_used(env, DEFAULT_BALLOT_ID, nullifier)
    }

    /// Return the Merkle root for the default ballot (ID `0`).
    pub fn get_merkle_root(env: Env) -> Option<BytesN<32>> {
        Self::get_ballot_merkle_root(env, DEFAULT_BALLOT_ID)
    }

    // ── Internal helpers ──────────────────────────────────────────────────

    fn load_ballot(env: &Env, ballot_id: BallotId) -> Result<BallotMeta, VoteError> {
        env.storage()
            .persistent()
            .get(&DataKey::Ballot(ballot_id))
            .ok_or(VoteError::BallotNotFound)
    }

    fn check_admin(meta: &BallotMeta, caller: &Address) -> Result<(), VoteError> {
        if caller != &meta.admin {
            return Err(VoteError::Unauthorized);
        }
        Ok(())
    }
}
