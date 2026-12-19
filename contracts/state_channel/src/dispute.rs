use crate::channel::Channel;
use soroban_sdk::{symbol_short, Address, Env};
use retinax_common::{ChannelStatus, CommonError};

const CHALLENGE_PERIOD: u64 = 86400; // 1 day in seconds

pub fn unilateral_close(env: &Env, channel_id: u64, closer: Address) -> Result<(), CommonError> {
    let key = (symbol_short!("CHAN"), channel_id);
    let mut channel: Channel = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(CommonError::RecordNotFound)?;

    if channel.status != ChannelStatus::Open {
        return Err(CommonError::InvalidChannelState);
    }

    if closer != channel.patient && closer != channel.provider {
        return Err(CommonError::AccessDenied);
    }

    let dispute_window: u64 = env
        .storage()
        .persistent()
        .get(&(symbol_short!("CH_WIN"), channel_id))
        .or_else(|| env.storage().instance().get(&symbol_short!("DISP_WIN")))
        .unwrap_or(CHALLENGE_PERIOD);

    channel.status = ChannelStatus::Disputed;
    channel.challenge_end = Some(env.ledger().timestamp().saturating_add(dispute_window));
    env.storage().persistent().set(&key, &channel);

    Ok(())
}

pub fn submit_fraud_proof(
    env: &Env,
    channel_id: u64,
    nonce: u64,
    balance: u64,
    _sig: soroban_sdk::BytesN<64>,
) -> Result<(), CommonError> {
    let key = (symbol_short!("CHAN"), channel_id);
    let mut channel: Channel = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(CommonError::RecordNotFound)?;

    if channel.status != ChannelStatus::Disputed {
        return Err(CommonError::InvalidChannelState);
    }

    if let Some(end) = channel.challenge_end {
        if env.ledger().timestamp() > end {
            return Err(CommonError::InvalidChannelState);
        }
    }

    // Verify signature of the state transition
    // verify_state_sig(env, &channel, nonce, balance, sig)?;

    if balance > channel.capacity {
        return Err(CommonError::InvalidInput);
    }

    // Stale or replayed state is rejected. No penalty is recorded: Soroban
    // rolls back every storage write of a call that returns an error, so a
    // penalty written on this path could never persist.
    if nonce <= channel.nonce {
        return Err(CommonError::InvalidNonce);
    }

    channel.nonce = nonce;
    channel.balance = balance;
    env.storage().persistent().set(&key, &channel);

    Ok(())
}
