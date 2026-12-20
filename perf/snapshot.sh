#!/usr/bin/env bash
# snapshot.sh <db> : writes a canonical, ID-independent picture of a finished run to $WORK/<db>.snap/.
# Generated ids differ between runs, so everything is keyed by the logical staging_entry_id,
# which is copied from the template.
. "$(dirname "$0")/env.sh"
DB="$1"; S="$WORK/$DB.snap"; rm -rf "$S"; mkdir -p "$S"
q() { psql_db "$DB" "$2" > "$S/$1"; }
q 01_staging_final_status "select staging_entry_id, status, processing_mode from staging_entry where discarded_at is null order by 1"
q 02_staging_status_counts "select status, processing_mode, count(*) from staging_entry where discarded_at is null group by 1,2 order by 1,2"
q 03_transactions_by_rule "select r.name, t.status, count(*), sum(t.credit_amount), sum(t.debit_amount) from transaction t join recon_rule r on r.id=t.rule_id where t.discarded_at is null group by 1,2 order by 1,2"
q 04_entries_by_account "select a.name, e.status, e.balance_direction, count(*), sum(e.amount) from entry e join account a on a.id=e.account_id where e.discarded_at is null group by 1,2,3 order by 1,2,3"
q 05_account_balances "select name, initial_balance, matched_debits, matched_credits, pending_debits, pending_credits, expected_debits, expected_credits, mismatched_debits, mismatched_credits, posted_debits, posted_credits from account order by name"
q 06_row_counts "select 'transaction', count(*), count(*) filter (where discarded_at is null) from transaction union all select 'entry', count(*), count(*) filter (where discarded_at is null) from entry union all select 'staging_entry', count(*), count(*) filter (where discarded_at is null) from staging_entry union all select 'search_expectation', count(*), count(*) filter (where status::text='expected') from search_expectation union all select 'search_group', count(*), 0 from search_group union all select 'search_duplicate', count(*), 0 from search_duplicate union all select 'search_entry_key', count(*), 0 from search_entry_key"
q 06b_link_flow_row_counts "select 'search_entry_link_key', count(*) from search_entry_link_key union all select 'entry_link', count(*) from entry_link union all select 'transaction_flow', count(*) from transaction_flow"
# One line per live transaction: rule, status, and the logical staging ids of its live entries.
q 07_transaction_signatures "select r.name || '|' || t.status || '|' || t.credit_amount || '|' || t.debit_amount || '|' || coalesce(string_agg(coalesce(se.staging_entry_id, 'expected:' || a.name || ':' || e.status || ':' || e.amount), ',' order by coalesce(se.staging_entry_id, 'expected:' || a.name || ':' || e.status || ':' || e.amount)), '') from transaction t join recon_rule r on r.id=t.rule_id left join entry e on e.logical_transaction_id=t.transaction_id and e.discarded_at is null left join account a on a.id=e.account_id left join staging_entry se on se.id=e.primary_staging_entry_id where t.discarded_at is null group by t.id, r.name, t.status, t.credit_amount, t.debit_amount order by 1"
q 08_linking_status "select a.name, e.linking_status, count(*) from entry e join account a on a.id=e.account_id where e.discarded_at is null group by 1,2 order by 1,2"
q 09_entry_links "select lc.name || '|' || el.status || '|' || coalesce(st.staging_entry_id, 'none') || '|' || coalesce(sc.staging_entry_id, 'none') from entry_link el join link_config lc on lc.id=el.link_config_id left join entry te on te.id=el.transaction_entry_id left join staging_entry st on st.id=te.primary_staging_entry_id left join entry ce on ce.id=el.confirmation_entry_id left join staging_entry sc on sc.id=ce.primary_staging_entry_id order by 1"
q 10b_flow_status "select flow_status, count(*) from entry_link group by 1 order by 1"
q 10_transaction_flows "select fc.name, count(*), sum(length(tf.payload::text)) from transaction_flow tf join flow_config fc on fc.id=tf.flow_config_id group by 1 order by 1"
q 11_archived_entries "select a.name, e.status, e.discarded_status, e.balance_direction, count(*), sum(e.amount), count(distinct e.discarded_data::text) from entry e join account a on a.id=e.account_id where e.discarded_at is not null group by 1,2,3,4 order by 1,2,3,4"
q 12_search_duplicate_status "select status, count(*) from search_duplicate group by 1 order by 1"
q 13_search_expectation_status "select r.name, s.status, count(*) from search_expectation s join recon_rule r on r.id=s.rule_id group by 1,2 order by 1,2"
q 14_staging_versions "select status, version, count(*) from staging_entry group by 1,2 order by 1,2"
# Live transactions whose entry_ids array does not list exactly the live entries of their version.
q 15_entry_ids_consistency "select t.status, count(*) filter (where coalesce((select array_agg(x::text order by x::text) from unnest(t.entry_ids) x), '{}') <> coalesce((select array_agg(e.id::text order by e.id::text) from entry e where e.logical_transaction_id=t.transaction_id and e.transaction_version=t.version), '{}')), count(*) from transaction t where t.discarded_at is null group by 1 order by 1"
for f in "$S"/*; do printf "%-28s lines=%-7s md5=%s\n" "$(basename "$f")" "$(wc -l < "$f" | tr -d ' ')" "$(md5 -q "$f")"; done
