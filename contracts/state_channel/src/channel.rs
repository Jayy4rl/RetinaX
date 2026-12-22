use soroban_sdk::{contracttype, symbol_short, xdr::ToXdr, Address, Bytes, BytesN, Env, Symbol};
use retinax_common::{ChannelStatus, CommonError};

#[contracttype]
#[derive(Clone, Debug)]
pub struct Channel {
    pub id: u64,
    pub patient: Address,
    pub provider: Address,
    pub capacity: u64,
    pub balance: u64,
    pub nonce: u64,
    pub status: ChannelStatus,
    pub challenge_end: Option<u64>,
    pub intermediary: Option<Address>,
    /// Ed25519 public key whose signatures speak for the patient.
    pub patient_key: BytesN<32>,
    /// Ed25519 public key whose signatures speak for the provider.
    pub provider_key: BytesN<32>,
    /// The participant that started a unilateral close, if any.
    pub closer: Option<Address>,
}

/// Signed operation: cooperative close (`value` is the final balance).
pub const OP_CLOSE: u8 = 1;
/// Signed operation: rebalance (`value` is the new capacity).
pub const OP_REBALANCE: u8 = 2;
/// Signed operation: a channel state used as dispute evidence (`value` is the balance).
pub const OP_STATE: u8 = 3;

const MESSAGE_DOMAIN: &[u8] = b"RetinaX-StateChannel-v1";

/// The one canonical message both parties sign: a domain tag, the operation,
/// the network id, this contract's address, the channel id, the value (balance or
/// capacity) and the nonce, so a signature cannot be replayed on another
/// channel, contract, network or operation.
pub fn signing_message(env: &Env, channel_id: u64, op: u8, value: u64, nonce: u64) -> Bytes {
    let mut message = Bytes::from_slice(env, MESSAGE_DOMAIN);
    message.push_back(op);
    message.extend_from_array(&env.ledger().network_id().to_array());
    message.append(&env.current_contract_address().to_xdr(env));
    message.extend_from_array(&channel_id.to_be_bytes());
    message.extend_from_array(&value.to_be_bytes());
    message.extend_from_array(&nonce.to_be_bytes());
    message
}

/// Traps (fails the call) unless `signature` is a valid Ed25519 signature of
/// `message` by `public_key`.
fn verify(env: &Env, public_key: &BytesN<32>, message: &Bytes, signature: &BytesN<64>) {
    env.crypto().ed25519_verify(public_key, message, signature);
}

const CHANNEL_CTR: Symbol = symbol_short!("CH_CTR");

pub fn open(
    env: &Env,
    patient: Address,
    provider: Address,
    capacity: u64,
    patient_key: BytesN<32>,
    provider_key: BytesN<32>,
) -> Result<u64, CommonError> {
    let mut id: u64 = env.storage().instance().get(&CHANNEL_CTR).unwrap_or(0);
    id += 1;
    env.storage().instance().set(&CHANNEL_CTR, &id);

    let channel = Channel {
        id,
        patient,
        provider,
        capacity,
        balance: 0,
        nonce: 0,
        status: ChannelStatus::Open,
        challenge_end: None,
        intermediary: None,
        patient_key,
        provider_key,
        closer: None,
    };

    let key = (symbol_short!("CHAN"), id);
    env.storage().persistent().set(&key, &channel);
    Ok(id)
}

pub fn open_with_timeout(
    env: &Env,
    patient: Address,
    provider: Address,
    capacity: u64,
    dispute_window: u64,
    patient_key: BytesN<32>,
    provider_key: BytesN<32>,
) -> Result<u64, CommonError> {
    if dispute_window == 0 {
        return Err(CommonError::InvalidInput);
    }
    let id = open(env, patient, provider, capacity, patient_key, provider_key)?;
    env.storage()
        .persistent()
        .set(&(symbol_short!("CH_WIN"), id), &dispute_window);
    Ok(id)
}

pub fn cooperative_close(
    env: &Env,
    channel_id: u64,
    balance: u64,
    nonce: u64,
    patient_sig: BytesN<64>,
    provider_sig: BytesN<64>,
) -> Result<(), CommonError> {
    let key = (symbol_short!("CHAN"), channel_id);
    let mut channel: Channel = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(CommonError::RecordNotFound)?;

    if channel.status != ChannelStatus::Open {
        return Err(CommonError::InvalidChannelState);
    }

    let locked = load_locked(env, channel_id);
    if balance
        .checked_add(locked)
        .map(|total| total > channel.capacity)
        .unwrap_or(true)
    {
        return Err(CommonError::InvalidInput);
    }

    // A close must carry a newer state than the one on record.
    if nonce <= channel.nonce {
        return Err(CommonError::InvalidNonce);
    }

    // Both parties must have signed exactly this channel, balance and nonce.
    let message = signing_message(env, channel_id, OP_CLOSE, balance, nonce);
    verify(env, &channel.patient_key, &message, &patient_sig);
    verify(env, &channel.provider_key, &message, &provider_sig);

    channel.balance = balance;
    channel.nonce = nonce;
    channel.status = ChannelStatus::Settled; // Cooperative close settles immediately
    env.storage().persistent().set(&key, &channel);

    Ok(())
}

pub fn rebalance(
    env: &Env,
    channel_id: u64,
    new_capacity: u64,
    patient_sig: BytesN<64>,
    provider_sig: BytesN<64>,
) -> Result<(), CommonError> {
    let key = (symbol_short!("CHAN"), channel_id);
    let mut channel: Channel = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(CommonError::RecordNotFound)?;

    if channel.status != ChannelStatus::Open {
        return Err(CommonError::InvalidChannelState);
    }

    // Both parties must have signed this capacity for the next nonce, so a
    // rebalance signature cannot be replayed.
    let next_nonce = channel.nonce.saturating_add(1);
    let message = signing_message(env, channel_id, OP_REBALANCE, new_capacity, next_nonce);
    verify(env, &channel.patient_key, &message, &patient_sig);
    verify(env, &channel.provider_key, &message, &provider_sig);

    channel.capacity = new_capacity;
    channel.nonce = next_nonce;
    env.storage().persistent().set(&key, &channel);
    Ok(())
}

pub fn open_multi_hop(
    env: &Env,
    patient: Address,
    provider: Address,
    intermediary: Address,
    capacity: u64,
    patient_key: BytesN<32>,
    provider_key: BytesN<32>,
) -> Result<u64, CommonError> {
    let mut id: u64 = env.storage().instance().get(&CHANNEL_CTR).unwrap_or(0);
    id += 1;
    env.storage().instance().set(&CHANNEL_CTR, &id);

    let channel = Channel {
        id,
        patient,
        provider,
        capacity,
        balance: 0,
        nonce: 0,
        status: ChannelStatus::Open,
        challenge_end: None,
        intermediary: Some(intermediary),
        patient_key,
        provider_key,
        closer: None,
    };

    let key = (symbol_short!("CHAN"), id);
    env.storage().persistent().set(&key, &channel);
    Ok(id)
}

// ── Multi-hop Hash Time-Locked Contracts (HTLC) (#605) ───────────────────────

const HTLC_KEY: Symbol = symbol_short!("HTLC");
const HTLC_LCK: Symbol = symbol_short!("HTLC_LCK");

/// Lifecycle state of a hash time-locked update on a multi-hop channel.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum HtlcStatus {
    Locked = 0,
    Claimed = 1,
    Refunded = 2,
}

/// Pending or finalized hash time-locked update keyed by `(HTLC, channel_id, hash_lock)`.
///
/// Kept outside [`Channel`] so adding HTLC support does not break existing
/// channel storage layouts.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Htlc {
    pub channel_id: u64,
    pub sender: Address,
    pub receiver: Address,
    pub amount: u64,
    pub hash_lock: BytesN<32>,
    /// Ledger timestamp after which the sender may refund an unclaimed HTLC.
    pub timelock: u64,
    pub status: HtlcStatus,
}

fn load_channel(env: &Env, channel_id: u64) -> Result<Channel, CommonError> {
    env.storage()
        .persistent()
        .get(&(symbol_short!("CHAN"), channel_id))
        .ok_or(CommonError::RecordNotFound)
}

fn load_locked(env: &Env, channel_id: u64) -> u64 {
    env.storage()
        .persistent()
        .get(&(HTLC_LCK, channel_id))
        .unwrap_or(0)
}

/// Lock `amount` on a multi-hop channel under `hash_lock` until `timelock`.
///
/// The channel sender (`channel.patient`) must authorize the lock. On hop 1
/// (`patient -> intermediary`) and hop 2 (`intermediary -> provider`), the
/// intermediary therefore commits its outgoing liquidity explicitly on hop 2
/// with a strictly shorter timelock than hop 1 so it can always claim hop 1
/// after the recipient reveals the preimage.
///
/// Complexity: O(1) time, O(1) storage.
pub fn lock_htlc(
    env: &Env,
    channel_id: u64,
    amount: u64,
    hash_lock: BytesN<32>,
    timelock: u64,
) -> Result<(), CommonError> {
    let channel = load_channel(env, channel_id)?;
    if channel.status != ChannelStatus::Open {
        return Err(CommonError::InvalidChannelState);
    }
    if channel.intermediary.is_none() {
        return Err(CommonError::InvalidChannelState);
    }
    if amount == 0 || timelock <= env.ledger().timestamp() {
        return Err(CommonError::InvalidInput);
    }

    channel.patient.require_auth();

    let htlc_key = (HTLC_KEY, channel_id, hash_lock.clone());
    if env.storage().persistent().has(&htlc_key) {
        return Err(CommonError::InvalidTransition);
    }

    let locked = load_locked(env, channel_id);
    let committed = channel
        .balance
        .checked_add(locked)
        .and_then(|v| v.checked_add(amount))
        .ok_or(CommonError::InvalidInput)?;
    if committed > channel.capacity {
        return Err(CommonError::InvalidInput);
    }

    let htlc = Htlc {
        channel_id,
        sender: channel.patient,
        receiver: channel.provider,
        amount,
        hash_lock,
        timelock,
        status: HtlcStatus::Locked,
    };

    env.storage().persistent().set(&htlc_key, &htlc);
    env.storage()
        .persistent()
        .set(&(HTLC_LCK, channel_id), &(locked + amount));
    Ok(())
}

/// Atomically settle a linked two-hop HTLC route using `preimage`.
///
/// Validates:
/// - `in_channel` and `out_channel` are distinct `Open` multi-hop channels
///   linked through the same `intermediary` (`in.provider == interm`,
///   `out.patient == interm`, and both record `intermediary == Some(interm)`).
/// - Both HTLCs are `Locked`, unexpired (`now < out.timelock < in.timelock`),
///   and `in.amount >= out.amount` (allowing an optional routing fee margin).
/// - `sha256(preimage) == hash_lock`.
///
/// Soroban rolls back all storage writes on error, so either both hops settle
/// together or neither changes state.
///
/// Complexity: O(1) time, O(1) storage.
pub fn settle_two_hop(
    env: &Env,
    in_channel_id: u64,
    out_channel_id: u64,
    hash_lock: BytesN<32>,
    preimage: Bytes,
) -> Result<(), CommonError> {
    if in_channel_id == out_channel_id {
        return Err(CommonError::InvalidInput);
    }

    let computed: BytesN<32> = env.crypto().sha256(&preimage).into();
    if computed != hash_lock {
        return Err(CommonError::InvalidSignature);
    }

    let mut in_channel = load_channel(env, in_channel_id)?;
    let mut out_channel = load_channel(env, out_channel_id)?;
    if in_channel.status != ChannelStatus::Open || out_channel.status != ChannelStatus::Open {
        return Err(CommonError::InvalidChannelState);
    }

    let interm = in_channel
        .intermediary
        .clone()
        .ok_or(CommonError::InvalidChannelState)?;
    if out_channel.intermediary.as_ref() != Some(&interm)
        || in_channel.provider != interm
        || out_channel.patient != interm
    {
        return Err(CommonError::InvalidChannelState);
    }

    let in_key = (HTLC_KEY, in_channel_id, hash_lock.clone());
    let out_key = (HTLC_KEY, out_channel_id, hash_lock);
    let mut in_htlc: Htlc = env
        .storage()
        .persistent()
        .get(&in_key)
        .ok_or(CommonError::RecordNotFound)?;
    let mut out_htlc: Htlc = env
        .storage()
        .persistent()
        .get(&out_key)
        .ok_or(CommonError::RecordNotFound)?;

    if in_htlc.status != HtlcStatus::Locked || out_htlc.status != HtlcStatus::Locked {
        return Err(CommonError::AlreadySettled);
    }

    let now = env.ledger().timestamp();
    // Require strict timelock ordering so the intermediary always has a claim
    // buffer after the final recipient reveals the preimage on hop 2.
    if now >= out_htlc.timelock || in_htlc.timelock <= out_htlc.timelock {
        return Err(CommonError::InvalidInput);
    }
    if in_htlc.amount < out_htlc.amount {
        return Err(CommonError::InvalidInput);
    }

    let in_new_balance = in_channel
        .balance
        .checked_add(in_htlc.amount)
        .ok_or(CommonError::InvalidInput)?;
    let out_new_balance = out_channel
        .balance
        .checked_add(out_htlc.amount)
        .ok_or(CommonError::InvalidInput)?;
    if in_new_balance > in_channel.capacity || out_new_balance > out_channel.capacity {
        return Err(CommonError::InvalidInput);
    }

    in_htlc.status = HtlcStatus::Claimed;
    out_htlc.status = HtlcStatus::Claimed;
    in_channel.balance = in_new_balance;
    out_channel.balance = out_new_balance;
    in_channel.nonce = in_channel.nonce.saturating_add(1);
    out_channel.nonce = out_channel.nonce.saturating_add(1);

    let in_locked = load_locked(env, in_channel_id).saturating_sub(in_htlc.amount);
    let out_locked = load_locked(env, out_channel_id).saturating_sub(out_htlc.amount);

    env.storage().persistent().set(&in_key, &in_htlc);
    env.storage().persistent().set(&out_key, &out_htlc);
    env.storage()
        .persistent()
        .set(&(symbol_short!("CHAN"), in_channel_id), &in_channel);
    env.storage()
        .persistent()
        .set(&(symbol_short!("CHAN"), out_channel_id), &out_channel);
    env.storage()
        .persistent()
        .set(&(HTLC_LCK, in_channel_id), &in_locked);
    env.storage()
        .persistent()
        .set(&(HTLC_LCK, out_channel_id), &out_locked);

    Ok(())
}

/// Refund an expired, unclaimed HTLC, releasing its locked liquidity.
/// Permissionless after `htlc.timelock` so funds can never remain locked.
///
/// Complexity: O(1) time, O(1) storage.
pub fn refund_htlc(
    env: &Env,
    channel_id: u64,
    hash_lock: BytesN<32>,
) -> Result<(), CommonError> {
    let key = (HTLC_KEY, channel_id, hash_lock);
    let mut htlc: Htlc = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(CommonError::RecordNotFound)?;

    if htlc.status != HtlcStatus::Locked {
        return Err(CommonError::AlreadySettled);
    }
    if env.ledger().timestamp() < htlc.timelock {
        return Err(CommonError::ChallengePeriodActive);
    }

    htlc.status = HtlcStatus::Refunded;
    let locked = load_locked(env, channel_id).saturating_sub(htlc.amount);
    env.storage().persistent().set(&key, &htlc);
    env.storage()
        .persistent()
        .set(&(HTLC_LCK, channel_id), &locked);
    Ok(())
}

/// Retrieve an HTLC record for `(channel_id, hash_lock)`. O(1).
pub fn get_htlc(env: &Env, channel_id: u64, hash_lock: BytesN<32>) -> Option<Htlc> {
    env.storage()
        .persistent()
        .get(&(HTLC_KEY, channel_id, hash_lock))
}

/// Retrieve a channel record by ID. O(1).
pub fn get_channel(env: &Env, channel_id: u64) -> Option<Channel> {
    env.storage()
        .persistent()
        .get(&(symbol_short!("CHAN"), channel_id))
}

/// Retrieve the total liquidity currently reserved by locked HTLCs on `channel_id`. O(1).
pub fn get_locked_amount(env: &Env, channel_id: u64) -> u64 {
    load_locked(env, channel_id)
}
