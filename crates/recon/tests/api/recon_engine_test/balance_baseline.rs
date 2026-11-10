//! Sequential balance checkpoints using the existing reconciliation fixture runner.
//! Expected components are literal minor-unit amounts, independent of production delta math.

use rstest::rstest;

use api_models::{staging_entry::ApiStagingEntryCoarseStatus, transaction::ApiTransactionStatus};
use common_enums::{BalanceDirection, EntryStatus, SearchGroupStatus, StagingEntryProcessingMode};
use common_types::{
    recon_rule::strategies::one_to_one_strategy::SourceAccumulationMode,
    staging_entry::status::StagingEntryManualReviewData,
    transaction::status::{TransactionAmountMismatchData, TransactionMatchedData},
};

use super::{
    run_recon_engine_test,
    types::{
        ExpectedAccountBalances, ExpectedSearchExpectation, ReconRuleCustomConfig, ReconRuleEngine,
        ReconTestEntry, ReconTestEntryExpectedResultBuilder, StagingEntryData,
    },
};

fn source(id: &str, amount: i64) -> StagingEntryData {
    StagingEntryData::recon_staging_entry(
        amount,
        BalanceDirection::Credit,
        vec![
            ("transaction_id", Some(id)),
            ("batch_id", Some("batch")),
            ("match_rules_field_1", Some("same")),
        ],
        StagingEntryProcessingMode::Transaction,
    )
}

fn confirmation(id: &str, amount: i64, reference: &str) -> StagingEntryData {
    StagingEntryData::recon_staging_entry(
        amount,
        BalanceDirection::Debit,
        vec![
            ("transaction_id", Some(id)),
            ("reference_id", Some(reference)),
            ("match_rules_field_2", Some("same")),
        ],
        StagingEntryProcessingMode::Confirmation,
    )
}

fn expected(
    entries: Vec<(EntryStatus, f64, BalanceDirection)>,
    status: ApiTransactionStatus,
    version: i32,
    balances: Vec<ExpectedAccountBalances>,
) -> ReconTestEntryExpectedResultBuilder {
    ReconTestEntryExpectedResultBuilder::new()
        .expected_staging_entry_status(ApiStagingEntryCoarseStatus::Processed)
        .expected_entries_data(entries)
        .expected_transaction_status(status)
        .expected_transaction_version(version)
        .expected_account_balances(balances)
}

#[rstest]
#[case::single_single_credit(ReconRuleEngine::OneToOneSingleSingleV1(("oms".into(), "psp".into())), BalanceDirection::Credit)]
#[case::single_single_debit(ReconRuleEngine::OneToOneSingleSingleV1(("oms".into(), "psp".into())), BalanceDirection::Debit)]
#[case::single_many_credit(ReconRuleEngine::OneToOneSingleManyV1(("oms".into(), "psp".into())), BalanceDirection::Credit)]
#[case::single_many_debit(ReconRuleEngine::OneToOneSingleManyV1(("oms".into(), "psp".into())), BalanceDirection::Debit)]
#[actix_web::test]
async fn sequential_balance_single_source(
    #[case] rule: ReconRuleEngine,
    #[case] source_direction: BalanceDirection,
) {
    let single = matches!(rule, ReconRuleEngine::OneToOneSingleSingleV1(_));
    let mut source_entry = source("test_value", 10000);
    source_entry.entry_type = source_direction;
    let mut target_entry = confirmation("c1", 10000, "order_123");
    target_entry.entry_type = source_direction.opposite();
    let (source_components, target_components) = match source_direction {
        BalanceDirection::Credit => ((0, 10000), (10000, 0)),
        BalanceDirection::Debit => ((10000, 0), (0, 10000)),
    };
    run_recon_engine_test(
        rule,
        ReconRuleCustomConfig::default(),
        vec![
            ReconTestEntry::new(
                source_entry,
                expected(
                    vec![
                        (EntryStatus::Pending, 100.0, source_direction),
                        (EntryStatus::Expected, 100.0, source_direction.opposite()),
                    ],
                    ApiTransactionStatus::Expected,
                    1,
                    vec![
                        ExpectedAccountBalances::new("oms")
                            .pending(source_components.0, source_components.1),
                        ExpectedAccountBalances::new("psp")
                            .expected(target_components.0, target_components.1),
                    ],
                )
                .expected_search_expectations(vec![ExpectedSearchExpectation::new(
                    "psp",
                    "order_123",
                )])
                .build(),
                "oms",
            ),
            ReconTestEntry::new(
                target_entry,
                expected(
                    vec![
                        (EntryStatus::Matched, 100.0, source_direction),
                        (EntryStatus::Matched, 100.0, source_direction.opposite()),
                    ],
                    ApiTransactionStatus::Matched(TransactionMatchedData::Auto),
                    2,
                    vec![
                        ExpectedAccountBalances::new("oms")
                            .matched(source_components.0, source_components.1),
                        ExpectedAccountBalances::new("psp")
                            .matched(target_components.0, target_components.1),
                    ],
                )
                .expected_search_expectations(if single {
                    vec![]
                } else {
                    vec![ExpectedSearchExpectation::new("psp", "order_123")]
                })
                .build(),
                "psp",
            ),
        ],
    )
    .await;
}

// Characterizes a current SingleSingle limitation, NOT a balanced-ledger invariant:
// any real target replaces the entire Expected placeholder, even when underpaid.
// The 60.00 gap is recorded as mismatch variance, not as a residual account balance
// or an active search expectation. Changing that behavior is separate business work.
#[actix_web::test]
async fn characterizes_single_single_underpayment_without_residual_expectation() {
    run_recon_engine_test(
        ReconRuleEngine::OneToOneSingleSingleV1(("oms".into(), "psp".into())),
        ReconRuleCustomConfig::default(),
        vec![
            ReconTestEntry::new(
                source("test_value", 10000),
                expected(
                    vec![
                        (EntryStatus::Pending, 100.0, BalanceDirection::Credit),
                        (EntryStatus::Expected, 100.0, BalanceDirection::Debit),
                    ],
                    ApiTransactionStatus::Expected,
                    1,
                    vec![
                        ExpectedAccountBalances::new("oms").pending(0, 10000),
                        ExpectedAccountBalances::new("psp").expected(10000, 0),
                    ],
                )
                .build(),
                "oms",
            ),
            ReconTestEntry::new(
                confirmation("c1", 4000, "order_123"),
                expected(
                    vec![
                        (EntryStatus::Pending, 100.0, BalanceDirection::Credit),
                        (EntryStatus::Mismatched, 40.0, BalanceDirection::Debit),
                    ],
                    ApiTransactionStatus::UnderAmount(TransactionAmountMismatchData::Mismatch),
                    2,
                    vec![
                        ExpectedAccountBalances::new("oms").pending(0, 10000),
                        ExpectedAccountBalances::new("psp").mismatched(4000, 0),
                    ],
                )
                .expected_transaction_amounts(100.0, 40.0)
                .expected_search_expectations(vec![])
                .build(),
                "psp",
            ),
        ],
    )
    .await;
}

#[rstest]
#[case::many_single_versioned(false, false)]
#[case::many_single_incremental(false, true)]
#[case::many_many(true, false)]
#[actix_web::test]
async fn sequential_balance_group_evolution(#[case] many_targets: bool, #[case] incremental: bool) {
    let rule = if many_targets {
        ReconRuleEngine::OneToOneManyManyV1(("oms".into(), "psp".into()))
    } else {
        ReconRuleEngine::OneToOneManySingleV1(("oms".into(), "psp".into()))
    };
    let config = ReconRuleCustomConfig::default().set_source_accumulation_mode(if incremental {
        SourceAccumulationMode::IncrementalWhileExpected
    } else {
        SourceAccumulationMode::Versioned
    });
    let second_version = if incremental { 1 } else { 2 };
    run_recon_engine_test(
        rule,
        config,
        vec![
            ReconTestEntry::new(
                source("s1", 1000),
                expected(
                    vec![
                        (EntryStatus::Pending, 10.0, BalanceDirection::Credit),
                        (EntryStatus::Expected, 10.0, BalanceDirection::Debit),
                    ],
                    ApiTransactionStatus::Expected,
                    1,
                    vec![
                        ExpectedAccountBalances::new("oms").pending(0, 1000),
                        ExpectedAccountBalances::new("psp").expected(1000, 0),
                    ],
                )
                .expected_search_group_status(SearchGroupStatus::Active)
                .expected_search_expectations(vec![ExpectedSearchExpectation::new("psp", "batch")])
                .build(),
                "oms",
            ),
            ReconTestEntry::new(
                source("s2", 1000),
                expected(
                    vec![
                        (EntryStatus::Pending, 10.0, BalanceDirection::Credit),
                        (EntryStatus::Pending, 10.0, BalanceDirection::Credit),
                        (EntryStatus::Expected, 20.0, BalanceDirection::Debit),
                    ],
                    ApiTransactionStatus::Expected,
                    second_version,
                    vec![
                        ExpectedAccountBalances::new("oms").pending(0, 2000),
                        ExpectedAccountBalances::new("psp").expected(2000, 0),
                    ],
                )
                .expected_search_group_status(SearchGroupStatus::Active)
                .expected_search_expectations(vec![ExpectedSearchExpectation::new("psp", "batch")])
                .build(),
                "oms",
            ),
            ReconTestEntry::new(
                // The default ManySingle fixture maps source batch_id to target
                // transaction_id; ManyMany maps it to reference_id instead.
                confirmation(if many_targets { "c1" } else { "batch" }, 2000, "batch"),
                expected(
                    vec![
                        (EntryStatus::Matched, 10.0, BalanceDirection::Credit),
                        (EntryStatus::Matched, 10.0, BalanceDirection::Credit),
                        (EntryStatus::Matched, 20.0, BalanceDirection::Debit),
                    ],
                    ApiTransactionStatus::Matched(TransactionMatchedData::Auto),
                    second_version + 1,
                    vec![
                        ExpectedAccountBalances::new("oms").matched(0, 2000),
                        ExpectedAccountBalances::new("psp").matched(2000, 0),
                    ],
                )
                .expected_search_group_status(SearchGroupStatus::Active)
                .expected_search_expectations(if many_targets {
                    vec![ExpectedSearchExpectation::new("psp", "batch")]
                } else {
                    vec![]
                })
                .build(),
                "psp",
            ),
        ],
    )
    .await;
}

#[actix_web::test]
async fn sequential_failures_preserve_balances_and_allow_later_matching() {
    run_recon_engine_test(
        ReconRuleEngine::OneToOneSingleSingleV1(("oms".into(), "psp".into())),
        ReconRuleCustomConfig::default(),
        vec![
            ReconTestEntry::failure(
                source("does-not-trigger-rule", 10000),
                StagingEntryManualReviewData::NoRulesFound,
                vec![
                    ExpectedAccountBalances::new("oms"),
                    ExpectedAccountBalances::new("psp"),
                ],
                "oms",
            ),
            ReconTestEntry::failure(
                confirmation("early-confirmation", 10000, "order_123"),
                StagingEntryManualReviewData::NoExpectationEntryFound,
                vec![
                    ExpectedAccountBalances::new("oms"),
                    ExpectedAccountBalances::new("psp"),
                ],
                "psp",
            ),
            ReconTestEntry::new(
                source("test_value", 10000),
                expected(
                    vec![
                        (EntryStatus::Pending, 100.0, BalanceDirection::Credit),
                        (EntryStatus::Expected, 100.0, BalanceDirection::Debit),
                    ],
                    ApiTransactionStatus::Expected,
                    1,
                    vec![
                        ExpectedAccountBalances::new("oms").pending(0, 10000),
                        ExpectedAccountBalances::new("psp").expected(10000, 0),
                    ],
                )
                .expected_search_expectations(vec![ExpectedSearchExpectation::new(
                    "psp",
                    "order_123",
                )])
                .build(),
                "oms",
            ),
            ReconTestEntry::failure(
                source("test_value", 10000),
                StagingEntryManualReviewData::DuplicateEntry,
                vec![
                    ExpectedAccountBalances::new("oms").pending(0, 10000),
                    ExpectedAccountBalances::new("psp").expected(10000, 0),
                ],
                "oms",
            ),
            ReconTestEntry::new(
                confirmation("later-confirmation", 10000, "order_123"),
                expected(
                    vec![
                        (EntryStatus::Matched, 100.0, BalanceDirection::Credit),
                        (EntryStatus::Matched, 100.0, BalanceDirection::Debit),
                    ],
                    ApiTransactionStatus::Matched(TransactionMatchedData::Auto),
                    2,
                    vec![
                        ExpectedAccountBalances::new("oms").matched(0, 10000),
                        ExpectedAccountBalances::new("psp").matched(10000, 0),
                    ],
                )
                .expected_search_expectations(vec![])
                .build(),
                "psp",
            ),
        ],
    )
    .await;
}

#[actix_web::test]
async fn sequential_balance_multiple_target_accounts() {
    run_recon_engine_test(
        ReconRuleEngine::OneToManySingleSingleV1((
            "oms".into(),
            vec![("psp1".into(), 30.0), ("psp2".into(), 70.0)],
        )),
        ReconRuleCustomConfig::default(),
        vec![
            ReconTestEntry::new(
                source("test_value", 10000),
                expected(
                    vec![
                        (EntryStatus::Pending, 100.0, BalanceDirection::Credit),
                        (EntryStatus::Expected, 30.0, BalanceDirection::Debit),
                        (EntryStatus::Expected, 70.0, BalanceDirection::Debit),
                    ],
                    ApiTransactionStatus::Expected,
                    1,
                    vec![
                        ExpectedAccountBalances::new("oms").pending(0, 10000),
                        ExpectedAccountBalances::new("psp1").expected(3000, 0),
                        ExpectedAccountBalances::new("psp2").expected(7000, 0),
                    ],
                )
                .expected_search_expectations(vec![
                    ExpectedSearchExpectation::new("psp1", "order_123"),
                    ExpectedSearchExpectation::new("psp2", "order_123"),
                ])
                .build(),
                "oms",
            ),
            ReconTestEntry::new(
                confirmation("c1", 3000, "order_123"),
                expected(
                    vec![
                        (EntryStatus::Pending, 100.0, BalanceDirection::Credit),
                        (EntryStatus::Pending, 30.0, BalanceDirection::Debit),
                        (EntryStatus::Expected, 70.0, BalanceDirection::Debit),
                    ],
                    ApiTransactionStatus::UnderAmount(TransactionAmountMismatchData::Expected),
                    2,
                    vec![
                        ExpectedAccountBalances::new("oms").pending(0, 10000),
                        ExpectedAccountBalances::new("psp1").pending(3000, 0),
                        ExpectedAccountBalances::new("psp2").expected(7000, 0),
                    ],
                )
                .expected_search_expectations(vec![ExpectedSearchExpectation::new(
                    "psp2",
                    "order_123",
                )])
                .build(),
                "psp1",
            ),
            ReconTestEntry::new(
                confirmation("c2", 7000, "order_123"),
                expected(
                    vec![
                        (EntryStatus::Matched, 100.0, BalanceDirection::Credit),
                        (EntryStatus::Matched, 30.0, BalanceDirection::Debit),
                        (EntryStatus::Matched, 70.0, BalanceDirection::Debit),
                    ],
                    ApiTransactionStatus::Matched(TransactionMatchedData::Auto),
                    3,
                    vec![
                        ExpectedAccountBalances::new("oms").matched(0, 10000),
                        ExpectedAccountBalances::new("psp1").matched(3000, 0),
                        ExpectedAccountBalances::new("psp2").matched(7000, 0),
                    ],
                )
                .expected_search_expectations(vec![])
                .build(),
                "psp2",
            ),
        ],
    )
    .await;
}
