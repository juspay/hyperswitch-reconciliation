//! Account balance deltas and the per-transaction accumulator that persists them.
//!
//! Entry writes never touch the `account` table directly. They register the balance
//! effect of each entry in an [`AccountBalanceAccumulator`], and the owner of the
//! enclosing database transaction flushes the net result once, just before commit.
//!
//! The flush issues one additive `UPDATE` per affected account, in ascending account
//! ID order. Because every transaction in the system acquires its account row locks
//! in the same order, concurrent commits that share accounts cannot deadlock, however
//! the reconciliation rules connect those accounts.
//!
//! Invariant: inside a transaction that uses an accumulator, the flush must be the only
//! statement that writes the `account` table. Any earlier account write takes its row
//! lock out of order and silently voids the guarantee.

use std::collections::BTreeMap;

use async_bb8_diesel::AsyncRunQueryDsl;
use common_enums::{BalanceDirection, EntryStatus};
use common_types::units::MinorUnit;
use common_utils::date_time;
use diesel::prelude::*;
use error_stack::{report, ResultExt};

use crate::{errors::DatabaseError, query::generics, schema::account, PgPooledConn, StorageResult};

/// Net change to the ten balance components of one account, in minor units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BalanceDelta {
    pub pending_credits: i64,
    pub pending_debits: i64,
    pub matched_credits: i64,
    pub matched_debits: i64,
    pub expected_credits: i64,
    pub expected_debits: i64,
    pub mismatched_credits: i64,
    pub mismatched_debits: i64,
    pub posted_credits: i64,
    pub posted_debits: i64,
}

impl BalanceDelta {
    pub fn is_zero(&self) -> bool {
        *self == Self::default()
    }

    /// Component-wise negation; `None` if any component is `i64::MIN`.
    pub fn checked_neg(self) -> Option<Self> {
        Some(Self {
            pending_credits: self.pending_credits.checked_neg()?,
            pending_debits: self.pending_debits.checked_neg()?,
            matched_credits: self.matched_credits.checked_neg()?,
            matched_debits: self.matched_debits.checked_neg()?,
            expected_credits: self.expected_credits.checked_neg()?,
            expected_debits: self.expected_debits.checked_neg()?,
            mismatched_credits: self.mismatched_credits.checked_neg()?,
            mismatched_debits: self.mismatched_debits.checked_neg()?,
            posted_credits: self.posted_credits.checked_neg()?,
            posted_debits: self.posted_debits.checked_neg()?,
        })
    }

    /// Component-wise addition; `None` on overflow of any component.
    pub fn checked_add(self, other: Self) -> Option<Self> {
        Some(Self {
            pending_credits: self.pending_credits.checked_add(other.pending_credits)?,
            pending_debits: self.pending_debits.checked_add(other.pending_debits)?,
            matched_credits: self.matched_credits.checked_add(other.matched_credits)?,
            matched_debits: self.matched_debits.checked_add(other.matched_debits)?,
            expected_credits: self.expected_credits.checked_add(other.expected_credits)?,
            expected_debits: self.expected_debits.checked_add(other.expected_debits)?,
            mismatched_credits: self
                .mismatched_credits
                .checked_add(other.mismatched_credits)?,
            mismatched_debits: self
                .mismatched_debits
                .checked_add(other.mismatched_debits)?,
            posted_credits: self.posted_credits.checked_add(other.posted_credits)?,
            posted_debits: self.posted_debits.checked_add(other.posted_debits)?,
        })
    }
}

/// Balance effect of a single entry: each status moves exactly one component, on the
/// side given by the entry's balance direction. Archived and Void entries move nothing.
pub fn calculate_balance_deltas(
    amount: i64,
    entry_type: BalanceDirection,
    status: EntryStatus,
) -> BalanceDelta {
    let mut delta = BalanceDelta::default();
    match (status, entry_type) {
        (EntryStatus::Posted, BalanceDirection::Credit) => delta.posted_credits = amount,
        (EntryStatus::Posted, BalanceDirection::Debit) => delta.posted_debits = amount,
        (EntryStatus::Pending, BalanceDirection::Credit) => delta.pending_credits = amount,
        (EntryStatus::Pending, BalanceDirection::Debit) => delta.pending_debits = amount,
        (EntryStatus::Expected, BalanceDirection::Credit) => delta.expected_credits = amount,
        (EntryStatus::Expected, BalanceDirection::Debit) => delta.expected_debits = amount,
        (EntryStatus::Mismatched, BalanceDirection::Credit) => delta.mismatched_credits = amount,
        (EntryStatus::Mismatched, BalanceDirection::Debit) => delta.mismatched_debits = amount,
        (EntryStatus::Matched, BalanceDirection::Credit) => delta.matched_credits = amount,
        (EntryStatus::Matched, BalanceDirection::Debit) => delta.matched_debits = amount,
        (EntryStatus::Archived | EntryStatus::Void, _) => {}
    }
    delta
}

/// Net balance changes for one database transaction, keyed by physical account ID.
///
/// A `BTreeMap` is used deliberately: its ascending iteration order is the account
/// lock order used by [`AccountBalanceAccumulator::flush`].
#[derive(Debug, Default)]
pub struct AccountBalanceAccumulator {
    deltas: BTreeMap<String, BalanceDelta>,
}

impl AccountBalanceAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register the effect of an entry that now exists with the given status.
    pub fn apply_entry(
        &mut self,
        account_id: &str,
        balance_direction: BalanceDirection,
        status: EntryStatus,
        amount: MinorUnit,
    ) -> StorageResult<()> {
        let delta = calculate_balance_deltas(amount.get_amount_as_i64(), balance_direction, status);
        self.add(account_id, delta)
    }

    /// Register the reversal of an entry that previously existed with `original_status`.
    pub fn reverse_entry(
        &mut self,
        account_id: &str,
        balance_direction: BalanceDirection,
        original_status: EntryStatus,
        amount: MinorUnit,
    ) -> StorageResult<()> {
        let delta = calculate_balance_deltas(
            amount.get_amount_as_i64(),
            balance_direction,
            original_status,
        )
        .checked_neg()
        .ok_or_else(|| report!(DatabaseError::Others))
        .attach_printable_lazy(|| {
            format!("Balance delta negation overflowed for account {account_id}")
        })?;
        self.add(account_id, delta)
    }

    fn add(&mut self, account_id: &str, delta: BalanceDelta) -> StorageResult<()> {
        let slot = self.deltas.entry(account_id.to_owned()).or_default();
        *slot = slot
            .checked_add(delta)
            .ok_or_else(|| report!(DatabaseError::Others))
            .attach_printable_lazy(|| {
                format!("Balance delta accumulation overflowed for account {account_id}")
            })?;
        Ok(())
    }

    /// Net deltas in ascending account ID order.
    pub fn deltas(&self) -> &BTreeMap<String, BalanceDelta> {
        &self.deltas
    }

    pub fn is_empty(&self) -> bool {
        self.deltas.is_empty()
    }

    /// Persist the net deltas with one additive `UPDATE` per account, in ascending
    /// account ID order. Must run inside the transaction that produced the deltas,
    /// after every entry write and before commit. Every account that was touched is
    /// updated, even when its net delta is zero, so `last_modified_at` always moves.
    /// A missing account fails the enclosing transaction.
    pub async fn flush(self, conn: &PgPooledConn) -> StorageResult<()> {
        for (account_id, delta) in self.deltas {
            let rows_updated = generics::db_metrics::track_database_call::<account::table, _, _>(
                diesel::update(account::table.filter(account::dsl::id.eq(account_id.clone())))
                    .set((
                        account::dsl::pending_credits
                            .eq(account::dsl::pending_credits + delta.pending_credits),
                        account::dsl::pending_debits
                            .eq(account::dsl::pending_debits + delta.pending_debits),
                        account::dsl::posted_credits
                            .eq(account::dsl::posted_credits + delta.posted_credits),
                        account::dsl::posted_debits
                            .eq(account::dsl::posted_debits + delta.posted_debits),
                        account::dsl::expected_credits
                            .eq(account::dsl::expected_credits + delta.expected_credits),
                        account::dsl::expected_debits
                            .eq(account::dsl::expected_debits + delta.expected_debits),
                        account::dsl::mismatched_credits
                            .eq(account::dsl::mismatched_credits + delta.mismatched_credits),
                        account::dsl::mismatched_debits
                            .eq(account::dsl::mismatched_debits + delta.mismatched_debits),
                        account::dsl::matched_credits
                            .eq(account::dsl::matched_credits + delta.matched_credits),
                        account::dsl::matched_debits
                            .eq(account::dsl::matched_debits + delta.matched_debits),
                        account::dsl::last_modified_at.eq(date_time::now()),
                    ))
                    .execute_async(conn),
                generics::db_metrics::DatabaseOperation::Update,
            )
            .await
            .change_context(DatabaseError::Others)
            .attach_printable_lazy(|| {
                format!("Error applying balance delta to account {account_id}")
            })?;

            if rows_updated != 1 {
                return Err(report!(DatabaseError::NotFound)).attach_printable_lazy(|| {
                    format!(
                        "Balance flush expected exactly one account row for {account_id}, updated {rows_updated}"
                    )
                });
            }
        }

        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn delta(f: impl FnOnce(&mut BalanceDelta)) -> BalanceDelta {
        let mut d = BalanceDelta::default();
        f(&mut d);
        d
    }

    #[rstest]
    #[case(EntryStatus::Posted, BalanceDirection::Credit, delta(|d| d.posted_credits = 100))]
    #[case(EntryStatus::Posted, BalanceDirection::Debit, delta(|d| d.posted_debits = 100))]
    #[case(EntryStatus::Pending, BalanceDirection::Credit, delta(|d| d.pending_credits = 100))]
    #[case(EntryStatus::Pending, BalanceDirection::Debit, delta(|d| d.pending_debits = 100))]
    #[case(EntryStatus::Expected, BalanceDirection::Credit, delta(|d| d.expected_credits = 100))]
    #[case(EntryStatus::Expected, BalanceDirection::Debit, delta(|d| d.expected_debits = 100))]
    #[case(EntryStatus::Mismatched, BalanceDirection::Credit, delta(|d| d.mismatched_credits = 100))]
    #[case(EntryStatus::Mismatched, BalanceDirection::Debit, delta(|d| d.mismatched_debits = 100))]
    #[case(EntryStatus::Matched, BalanceDirection::Credit, delta(|d| d.matched_credits = 100))]
    #[case(EntryStatus::Matched, BalanceDirection::Debit, delta(|d| d.matched_debits = 100))]
    #[case(
        EntryStatus::Archived,
        BalanceDirection::Credit,
        BalanceDelta::default()
    )]
    #[case(
        EntryStatus::Archived,
        BalanceDirection::Debit,
        BalanceDelta::default()
    )]
    #[case(EntryStatus::Void, BalanceDirection::Credit, BalanceDelta::default())]
    #[case(EntryStatus::Void, BalanceDirection::Debit, BalanceDelta::default())]
    fn each_status_moves_exactly_one_component(
        #[case] status: EntryStatus,
        #[case] entry_type: BalanceDirection,
        #[case] expected: BalanceDelta,
    ) {
        assert_eq!(calculate_balance_deltas(100, entry_type, status), expected);
    }

    #[test]
    fn apply_then_reverse_nets_to_zero() {
        let mut acc = AccountBalanceAccumulator::new();
        acc.apply_entry(
            "acc_1",
            BalanceDirection::Credit,
            EntryStatus::Pending,
            MinorUnit::new(250),
        )
        .unwrap();
        acc.reverse_entry(
            "acc_1",
            BalanceDirection::Credit,
            EntryStatus::Pending,
            MinorUnit::new(250),
        )
        .unwrap();

        assert_eq!(acc.deltas().len(), 1);
        assert!(acc.deltas()["acc_1"].is_zero());
    }

    #[test]
    fn repeated_accounts_accumulate_per_component() {
        let mut acc = AccountBalanceAccumulator::new();
        acc.apply_entry(
            "acc_1",
            BalanceDirection::Credit,
            EntryStatus::Pending,
            MinorUnit::new(100),
        )
        .unwrap();
        acc.apply_entry(
            "acc_1",
            BalanceDirection::Debit,
            EntryStatus::Pending,
            MinorUnit::new(200),
        )
        .unwrap();
        acc.apply_entry(
            "acc_1",
            BalanceDirection::Credit,
            EntryStatus::Posted,
            MinorUnit::new(150),
        )
        .unwrap();
        acc.apply_entry(
            "acc_2",
            BalanceDirection::Debit,
            EntryStatus::Expected,
            MinorUnit::new(75),
        )
        .unwrap();

        assert_eq!(
            acc.deltas()["acc_1"],
            delta(|d| {
                d.pending_credits = 100;
                d.pending_debits = 200;
                d.posted_credits = 150;
            })
        );
        assert_eq!(acc.deltas()["acc_2"], delta(|d| d.expected_debits = 75));
    }

    #[test]
    fn status_transition_moves_amount_between_components() {
        // Expected -> Posted replacement: reverse the Expected entry, apply the Posted one.
        let mut acc = AccountBalanceAccumulator::new();
        acc.reverse_entry(
            "acc_1",
            BalanceDirection::Debit,
            EntryStatus::Expected,
            MinorUnit::new(100),
        )
        .unwrap();
        acc.apply_entry(
            "acc_1",
            BalanceDirection::Debit,
            EntryStatus::Posted,
            MinorUnit::new(100),
        )
        .unwrap();

        assert_eq!(
            acc.deltas()["acc_1"],
            delta(|d| {
                d.expected_debits = -100;
                d.posted_debits = 100;
            })
        );
    }

    #[test]
    fn iteration_order_is_ascending_account_id_regardless_of_insertion_order() {
        let mut acc = AccountBalanceAccumulator::new();
        for id in ["acc_c", "acc_a", "acc_b", "acc_a"] {
            acc.apply_entry(
                id,
                BalanceDirection::Credit,
                EntryStatus::Pending,
                MinorUnit::new(1),
            )
            .unwrap();
        }

        let order: Vec<&str> = acc.deltas().keys().map(String::as_str).collect();
        assert_eq!(order, vec!["acc_a", "acc_b", "acc_c"]);
    }

    #[test]
    fn accumulation_overflow_is_an_error_not_a_wrap() {
        let mut acc = AccountBalanceAccumulator::new();
        acc.apply_entry(
            "acc_1",
            BalanceDirection::Credit,
            EntryStatus::Pending,
            MinorUnit::new(i64::MAX),
        )
        .unwrap();

        let result = acc.apply_entry(
            "acc_1",
            BalanceDirection::Credit,
            EntryStatus::Pending,
            MinorUnit::new(1),
        );

        assert!(result.is_err());
    }

    #[test]
    fn reversal_of_min_amount_is_an_error_not_a_wrap() {
        let mut acc = AccountBalanceAccumulator::new();

        let result = acc.reverse_entry(
            "acc_1",
            BalanceDirection::Credit,
            EntryStatus::Pending,
            MinorUnit::new(i64::MIN),
        );

        assert!(result.is_err());
    }

    #[test]
    fn checked_add_and_neg_cover_every_component() {
        let all_ones = delta(|d| {
            d.pending_credits = 1;
            d.pending_debits = 1;
            d.matched_credits = 1;
            d.matched_debits = 1;
            d.expected_credits = 1;
            d.expected_debits = 1;
            d.mismatched_credits = 1;
            d.mismatched_debits = 1;
            d.posted_credits = 1;
            d.posted_debits = 1;
        });

        assert!(all_ones
            .checked_add(all_ones.checked_neg().unwrap())
            .unwrap()
            .is_zero());
        assert_eq!(
            all_ones.checked_add(all_ones).unwrap(),
            delta(|d| {
                d.pending_credits = 2;
                d.pending_debits = 2;
                d.matched_credits = 2;
                d.matched_debits = 2;
                d.expected_credits = 2;
                d.expected_debits = 2;
                d.mismatched_credits = 2;
                d.mismatched_debits = 2;
                d.posted_credits = 2;
                d.posted_debits = 2;
            })
        );
    }
}
