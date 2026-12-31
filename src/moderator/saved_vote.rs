//! Locate a saved secret for a mined commitment. Committee intent is not part
//! of the commitment domain and can differ from the committee assigned on chain.
use crate::browser::BrowserResult as Result;
use swarm_core::recovery::{VoteContext, VoteRecord};

pub(crate) fn matching_record(
    context: &VoteContext,
    commitment: &str,
    records: &[VoteRecord],
) -> Result<VoteRecord> {
    let context = context.clone().normalized().map_err(|e| e.0)?;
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
        record.check_commitment().map_err(|e| e.0)?;
        if found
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
