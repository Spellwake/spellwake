//! Frozen candidate and own approval contracts; trusted publication remains a private producer.
use crate::{amount::Amount, commands::CommandDisposition, progression::validate_page};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
/// Original ordered approvals; empty clears and retries preserve the original order.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReplaceBallot {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub request_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid_list")]
    pub set_ids: Vec<Uuid>,
}
impl ReplaceBallot {
    /// # Errors
    /// Rejects absent request identity, repeated/nil approvals or more than ten choices.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.request_id.is_nil()
            || self.set_ids.len() > 10
            || self.set_ids.iter().any(Uuid::is_nil)
            || self.set_ids.iter().collect::<BTreeSet<_>>().len() != self.set_ids.len()
        {
            return Err("invalid original ballot approvals");
        }
        Ok(())
    }
}
impl ReplaceBallot {
    /// Bind original-season recovery while keeping outer request failures out of stored rejections.
    pub fn valid_disposition(&self, season: Uuid, disposition: &BallotDisposition) -> bool {
        match disposition {
            CommandDisposition::Accepted { ack } => ack.valid(season, self),
            CommandDisposition::Rejected { errors } => terminal_failure(errors),
            _ => true,
        }
    }
}
/// Approval count is the command's own accepted count, not the current ballot after later edits.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BallotAck {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub resource_id: Uuid,
    pub approvals: Amount,
}
impl BallotAck {
    /// Check the original season and accepted approval count, preserving the original array order.
    pub fn valid(&self, season: Uuid, input: &ReplaceBallot) -> bool {
        self.resource_id == season && self.approvals == Amount::from(input.set_ids.len() as u64)
    }
}
/// Exact recovery of the original human command, independent of current cutoff/eligibility.
pub type BallotDisposition = CommandDisposition<BallotAck>;

pub(crate) fn terminal_failure(errors: &BTreeMap<String, String>) -> bool {
    errors.len() == 1
        && errors.iter().all(|(k, v)| {
            matches!(
                (k.as_str(), v.as_str()),
                ("account", "unavailable" | "qualifying real game required")
                    | ("ballot", "closed or unavailable")
                    | ("sets", "outside frozen candidates")
            )
        })
}
/// Only a month and aggregate count are public; account-list hashes remain private.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PopulationMonth {
    pub month: String,
    pub accounts: Amount,
}
fn present_crucible_winners<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<Vec<BallotCrucibleWinner>>, D::Error> {
    crate::provider_json::objects(input).map(Some)
}
/// One automatic Crucible rotation set included in a finalized quarterly supply drop.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BallotCrucibleWinner {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub set_id: Uuid,
    pub set_code: String,
    pub name: String,
    pub drop_quantity: Amount,
}
/// Finalized public aggregates, distinct from unavailable publication.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BallotPublication {
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub population: Vec<PopulationMonth>,
    pub population_sum: Amount,
    pub coefficient: Amount,
    pub quantity: Amount,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_crucible_winners"
    )]
    pub crucible_winners: Option<Vec<BallotCrucibleWinner>>,
}
/// Candidate labels and own selection, with no live vote tally.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BallotCandidate {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub set_id: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_kind: Option<String>,
    pub approved: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    pub final_approvals: Option<Amount>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub winner: Option<bool>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub drop_quantity: Option<Amount>,
}
/// Paged frozen candidates plus separately bounded own approvals and published aggregates.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BallotPage {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub account_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub season_id: Uuid,
    pub cutoff: DateTime<Utc>,
    pub opened_at: DateTime<Utc>,
    pub is_open: bool,
    pub can_vote: bool,
    pub qualifies: bool,
    #[serde(deserialize_with = "crate::identifiers::uuid_list")]
    pub approved_set_ids: Vec<Uuid>,
    #[serde(deserialize_with = "crate::provider_json::optional_object")]
    pub publication: Option<BallotPublication>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub items: Vec<BallotCandidate>,
    #[serde(deserialize_with = "crate::identifiers::nullable_uuid")]
    pub next_cursor: Option<Uuid>,
}
impl BallotPage {
    /// # Errors
    /// Rejects foreign context, invented live tallies, malformed publication or inconsistent pages.
    pub fn validate(
        &self,
        owner: Uuid,
        season: Uuid,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<(), &'static str> {
        if owner.is_nil()
            || self.account_id != owner
            || self.season_id != season
            || self.opened_at >= self.cutoff
            || (self.can_vote && (!self.is_open || !self.qualifies))
            || self.approved_set_ids.len() > 10
            || self.approved_set_ids.iter().any(Uuid::is_nil)
            || self.approved_set_ids.windows(2).any(|p| p[0] >= p[1])
        {
            return Err("invalid ballot context");
        }
        validate_page(
            &self.items.iter().map(|r| r.set_id).collect::<Vec<_>>(),
            after,
            limit,
            self.next_cursor,
        )?;
        for item in &self.items {
            if item
                .slot_kind
                .as_deref()
                .is_some_and(|k| !matches!(k, "premier" | "supplemental" | "deep_cut"))
            {
                return Err("invalid candidate slot kind");
            }
            if item.approved != self.approved_set_ids.contains(&item.set_id) {
                return Err("invalid frozen candidate");
            }
            if self.publication.is_none() {
                if item.final_approvals.is_some()
                    || item.winner.is_some()
                    || item.drop_quantity.is_some()
                {
                    return Err("unexpected unpublished tally");
                }
            } else if item.final_approvals.is_none()
                || item.winner.is_none()
                || (item.winner == Some(true)) != item.drop_quantity.is_some()
            {
                return Err("invalid finalized candidate");
            }
        }
        if let Some(publication) = &self.publication {
            if self.is_open
                || publication.population.len() != 3
                || publication.coefficient.is_zero()
                || publication.coefficient.to_string().len() > 9
            {
                return Err("invalid final publication");
            }
            let mut total = Amount::from(0);
            let mut previous = None;
            for row in &publication.population {
                let month = NaiveDate::parse_from_str(&format!("{}-01", row.month), "%Y-%m-%d")
                    .map_err(|_| "invalid population month")?;
                if row.month.len() != 7
                    || previous.is_some_and(|p: NaiveDate| {
                        p.checked_add_months(chrono::Months::new(1)) != Some(month)
                    })
                {
                    return Err("invalid population sequence");
                }
                total = total
                    .checked_add(&row.accounts)
                    .map_err(|_| "invalid population sum")?;
                previous = Some(month);
            }
            if total != publication.population_sum {
                return Err("invalid population total");
            }
            if let Some(crucible_winners) = &publication.crucible_winners {
                let mut seen = BTreeSet::new();
                for winner in crucible_winners {
                    if winner.set_id.is_nil()
                        || winner.set_code.trim().is_empty()
                        || winner.name.trim().is_empty()
                        || !seen.insert(winner.set_id)
                    {
                        return Err("invalid crucible publication winner");
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ballot_page_validates_authoritative_slot_kind_and_crucible_winners() {
        let owner = Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap();
        let season = Uuid::parse_str("22222222-2222-4222-8222-222222222222").unwrap();

        let valid_v6 = r#"{"accountId":"11111111-1111-4111-8111-111111111111","seasonId":"22222222-2222-4222-8222-222222222222","cutoff":"2027-06-24T00:00:00Z","openedAt":"2027-04-08T00:00:00Z","isOpen":false,"canVote":false,"qualifies":true,"approvedSetIds":["55555555-5555-4555-8555-555555555555"],"publication":{"population":[{"month":"2027-03","accounts":"200"},{"month":"2027-04","accounts":"200"},{"month":"2027-05","accounts":"200"}],"populationSum":"600","coefficient":"76","quantity":"15200","crucibleWinners":[{"setId":"66666666-6666-4666-8666-666666666666","setCode":"AKH","name":"Amonkhet","dropQuantity":"1824"}]},"items":[{"setId":"55555555-5555-4555-8555-555555555555","name":"Foundations","slotKind":"premier","approved":true,"finalApprovals":"42","winner":true,"dropQuantity":"3400"}],"nextCursor":null}"#;
        let page: BallotPage = serde_json::from_str(valid_v6).unwrap();
        assert!(page.validate(owner, season, None, 100).is_ok());
        assert_eq!(page.items[0].slot_kind.as_deref(), Some("premier"));
        assert_eq!(
            page.publication
                .as_ref()
                .and_then(|p| p.crucible_winners.as_ref())
                .map(Vec::len),
            Some(1)
        );

        let invalid_slot = r#"{"accountId":"11111111-1111-4111-8111-111111111111","seasonId":"22222222-2222-4222-8222-222222222222","cutoff":"2027-06-24T00:00:00Z","openedAt":"2027-04-08T00:00:00Z","isOpen":true,"canVote":true,"qualifies":true,"approvedSetIds":[],"publication":null,"items":[{"setId":"55555555-5555-4555-8555-555555555555","name":"Foundations","slotKind":"invalid_bucket","approved":false,"finalApprovals":null,"winner":null,"dropQuantity":null}],"nextCursor":null}"#;
        let bad_slot: BallotPage = serde_json::from_str(invalid_slot).unwrap();
        assert!(bad_slot.validate(owner, season, None, 100).is_err());

        let null_crucible = r#"{"accountId":"11111111-1111-4111-8111-111111111111","seasonId":"22222222-2222-4222-8222-222222222222","cutoff":"2027-06-24T00:00:00Z","openedAt":"2027-04-08T00:00:00Z","isOpen":false,"canVote":false,"qualifies":true,"approvedSetIds":[],"publication":{"population":[{"month":"2027-03","accounts":"0"},{"month":"2027-04","accounts":"0"},{"month":"2027-05","accounts":"0"}],"populationSum":"0","coefficient":"76","quantity":"0","crucibleWinners":null},"items":[],"nextCursor":null}"#;
        assert!(serde_json::from_str::<BallotPage>(null_crucible).is_err());

        let dup_crucible = r#"{"accountId":"11111111-1111-4111-8111-111111111111","seasonId":"22222222-2222-4222-8222-222222222222","cutoff":"2027-06-24T00:00:00Z","openedAt":"2027-04-08T00:00:00Z","isOpen":false,"canVote":false,"qualifies":true,"approvedSetIds":[],"publication":{"population":[{"month":"2027-03","accounts":"0"},{"month":"2027-04","accounts":"0"},{"month":"2027-05","accounts":"0"}],"populationSum":"0","coefficient":"76","quantity":"0","crucibleWinners":[{"setId":"66666666-6666-4666-8666-666666666666","setCode":"AKH","name":"Amonkhet","dropQuantity":"0"},{"setId":"66666666-6666-4666-8666-666666666666","setCode":"AKH","name":"Amonkhet","dropQuantity":"0"}]},"items":[],"nextCursor":null}"#;
        let dup_page: BallotPage = serde_json::from_str(dup_crucible).unwrap();
        assert!(dup_page.validate(owner, season, None, 100).is_err());
    }
}
