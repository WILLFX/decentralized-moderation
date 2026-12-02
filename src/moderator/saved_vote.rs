//! Locate a saved secret for a mined commitment. Committee intent is not part
//! of the commitment domain and can differ from the committee assigned on chain.
use crate::browser::BrowserResult as Result;
use swarm_core::{
    moderator::{make_commitment, Uint256},
    recovery::{VoteContext, VoteRecord},
};

pub(crate) fn matching_record(
    context: &VoteContext,
    commitment: &str,
    records: &[VoteRecord],
) -> Result<VoteRecord> {
    let context = context.clone().normalized().map_err(|e| e.0)?;
    let chain = context
        .chain_id
        .parse::<u64>()
        .map_err(|_| "INVALID_RECORD")?;
    let case = Uint256::decimal(&context.case_id).map_err(|e| e.0)?;
    let mut found: Option<VoteRecord> = None;
    for record in records.iter().filter(|v| {
        v.chain_id == context.chain_id
            && v.contract.eq_ignore_ascii_case(&context.contract)
            && v.voter.eq_ignore_ascii_case(&context.voter)
            && v.case_id == context.case_id
            && v.round == context.round
            && v.commitment.eq_ignore_ascii_case(commitment)
    }) {
        let record = record.clone().normalized().map_err(|e| e.0)?;
        let computed = make_commitment(
            chain,
            &context.contract,
            case,
            context.round,
            &context.voter,
            record.vote,
            &record.salt,
        )
        .map_err(|e| e.0)?;
        if !computed.eq_ignore_ascii_case(commitment)
            || found
                .as_ref()
                .is_some_and(|old| old.vote != record.vote || old.salt != record.salt)
        {
            return Err("SECRET_MISMATCH");
        }
        if found.is_none() {
            found = Some(record);
        }
    }
    found.ok_or("SECRET_NOT_FOUND")
}
