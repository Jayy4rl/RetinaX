use soroban_sdk::{contracterror, contracttype, Address, BytesN};

pub type BallotId = u64;
pub type OptionIndex = u32;

/// Reserved ballot ID created by the legacy single-ballot `initialize` entry point.
pub const DEFAULT_BALLOT_ID: BallotId = 0;

/// Per-ballot configuration and lifecycle metadata.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BallotMeta {
    pub admin: Address,
    pub option_count: u32,
    /// Ledger timestamp (inclusive) when voting opens.
    pub open_time: u64,
    /// Ledger timestamp (exclusive) when voting closes.
    pub close_time: u64,
    /// Whether the ballot admin explicitly closed voting early.
    pub closed: bool,
}

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    /// Monotonic counter for `create_ballot` IDs (starts at 1; 0 reserved for `initialize`).
    NextBallotId,
    /// Ballot configuration keyed by `BallotId`.
    Ballot(BallotId),
    /// Vote count for `(ballot_id, option_index)`.
    Tally(BallotId, OptionIndex),
    /// Spent nullifier scoped to `(ballot_id, nullifier)`.
    Nullifier(BallotId, BytesN<32>),
    /// Eligible-voter Merkle root keyed by `BallotId`.
    MerkleRoot(BallotId),
    /// Groth16 verification key keyed by `BallotId`.
    VerificationKey(BallotId),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum VoteError {
    /// Voting is not open (closed early, before `open_time`, or at/after `close_time`).
    BallotNotOpen = 1,
    /// ZK proof verification failed or verification key is not configured.
    InvalidProof = 2,
    /// Nullifier has already been spent on this ballot.
    NullifierAlreadyUsed = 3,
    /// Option index is out of range or `option_count < 2`.
    InvalidOption = 4,
    /// Caller is not the ballot's administrator.
    Unauthorized = 5,
    /// Merkle root has not been configured for this ballot.
    MerkleRootNotSet = 6,
    /// No ballot exists for the given ID.
    BallotNotFound = 7,
    /// Invalid time window (`close_time <= open_time`).
    InvalidTimeWindow = 8,
}
