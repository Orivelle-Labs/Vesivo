// Run the real Rust fixtures. Exact names make deletion, renaming and ignoring
// a case visible even when libtest would otherwise report a successful run.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const core = {
  '收信、去重、补收和授权': [
    'inbox::tests::frozen_js_and_rust_match_directory_paging_messages_ledger_and_deletion',
    'inbox::tests::bad_binding_and_scope_loss_stop_before_reading',
    'inbox::tests::mentions::token_chain_reuses_exact_query_and_overlap_finds_a_late_index_result_after_restart',
    'inbox::tests::pagination::only_continuous_grants_can_carry_pages_and_only_with_a_valid_next_token',
    'inbox::tests::quotes::direct_fetch_is_deduplicated_charged_and_never_replayed_as_a_new_event',
    'agent::tests::topic_tests::mention_backfill_needs_the_regular_window_before_an_automatic_send',
    'agent::tests::inbox_tests::reconnect_combines_old_unanswered_questions_once_without_sending_or_choosing_for_owner',
  ],
  '起草、偏好、图片和云文档': [
    'agent::tests::archived_js_matches_draft_with_explicit_broadcast_and_decision_prompt_changes',
    'agent::tests::communication_tests::personalized_draft_and_rewrite_use_the_latest_preferences_but_only_to_write',
    'agent::tests::vision_tests::image_caption_bursts_are_ordered_across_polls_and_revoke_the_old_draft',
    'agent::tests::vision_tests::private_picture_only_follows_automatic_delivery_and_collection_only_never_reads_pixels',
    'agent::tests::cloud_tests::cloud_turn_review_is_mandatory_and_only_metadata_is_stored',
    'agent::tests::cloud_tests::a_cross_thread_quote_never_opens_the_other_threads_document',
  ],
  '自动发送例外、逐条审批和接管': [
    'agent::tests::no_automatic_send_before_explicit_rule_or_for_old_draft',
    'agent::tests::bearer_automatic_send_still_requires_explicit_rule_and_new_turn',
    'agent::tests::inbox_tests::upgrade_keeps_old_auto_rules_from_sending_broadcast_replies_without_consent',
    'agent::tests::rewrite_tests::even_an_auto_rule_requires_confirmation_after_rewrite_and_recheck',
    'agent::tests::reaction_draft_tests::even_auto_mode_requires_owner_to_approve_one_exact_observed_reaction',
    'agent::tests::topic_tests::automatic_dispatch_requires_a_topic_and_respects_explicit_group_handoff',
    'agent::tests::fresh_followups_after_owner_speech_check_decisions_and_never_send_automatically',
  ],
  '委托计划、追问和本人决定': [
    'agent::tests::delegation_planning_tests::plan_uses_only_confirmed_applicable_memories_and_rechecks_all_bindings',
    'agent::tests::delegation_planning_tests::duplicate_names_require_owner_selection_even_when_model_guesses',
    'agent::tests::delegation_tests::first_message_requires_an_exact_revision_and_deduplicates_even_with_global_auto',
    'agent::tests::delegation_tests::auto_is_bound_to_a_fresh_necessary_question_for_a_confirmed_contact',
    'agent::tests::delegation_tests::routing::owner_speaking_clears_stale_follow_up_and_the_next_question_stays_in_review',
    'agent::tests::owner_decision_tests::withdrawing_a_pending_question_needs_the_current_follow_up_and_invalidates_old_choices',
  ],
  '关注和记忆的来源、确认、范围与撤销': [
    'agent::tests::archived_js_matches_direct_learning_and_group_watch_prompts_and_results',
    'agent::tests::focus_tests::unchanged_findings_deduplicate_and_only_a_new_urgent_transition_alerts',
    'agent::tests::focus_tests::takeover_keeps_group_watch_and_tasks_live_without_replying',
    'agent::tests::owner_task_and_memory_search_receive_only_typed_applicable_notes',
    'agent::tests::learning_tests::pending_source_uses_the_related_turn_and_respects_revocation',
    'agent::tests::learning_tests::confirm_with_scope_is_atomic_and_allows_explicit_global_for_either_category',
    'agent::tests::learning_tests::proposal_merge_confirmation_scope_and_deletion_respect_source_and_text_tombstones',
    'agent::tests::learning_tests::organization_tests::knowledge_update_requires_two_current_records_and_explicit_review_then_allows_undo',
  ],
  '未知回执和重启后核对': [
    'agent::tests::unknown_or_accepted_write_restarts_without_second_dispatch',
    'agent::tests::delegation_delivery_tests::unknown_receipt_only_rechecks_the_original_operation_even_after_restart',
    'agent::tests::reaction_draft_tests::an_unknown_result_can_only_be_read_back_even_after_expiry',
    'feishu::tests::unknown_calendar_writes_never_replay_on_restart',
    'inbox::tests::one_use_approval_and_restart_preserve_uuid_without_retry',
    'agent::tests::history_compatibility::mixed_history_remains_scoped_and_never_replays_after_counter_import',
  ],
  '暂停、休眠、重启和断开': [
    'regression::lifecycle_events_duplicates_and_update_barrier_match_js',
    'regression::update_handoff_retains_run_state_on_abort_restart_and_retry',
    'agent::tests::delegation_delivery_tests::pause_or_sleep_retires_even_a_fresh_owner_confirmation_before_dispatch',
    'agent::tests::focus_tests::pause_and_restart_keep_pending_work_and_crashes_do_not_restart_running_batches',
    'agent::tests::communication_tests::disconnect_keeps_saved_preferences_for_all_accounts_but_explicit_clear_removes_them',
    'feishu::tests::extension::disconnect_preempts_an_extension_and_never_resumes_the_login',
  ],
  '工具、任务和运行边界': [
    'agent::catalog::tests::model_tool_bytes_match_the_ten_original_schemas_in_order',
    'agent::schema::tests::closed_tool_surface',
    'agent::task_kind::tests::stored_key_families_keep_conversation_work_and_model_routes_distinct',
    'agent::task_kind::tests::follow_up_prompts_do_not_change_the_inbox_model_or_grant_delegation',
    'agent::tests::limits_tests::loop_limits_preserve_the_last_plan_and_never_dispatch_an_extra_call',
    'agent::tests::limits_tests::task_deadline_caps_each_call_and_rejects_the_last_subsecond',
    'agent::tests::limits_tests::ordinary_input_counts_utf8_json_escaping_and_the_offered_tools',
  ],
};

const worker = {
  '单任务执行、取消和迟到的回执': [
    'worker_tests::queued_updates_yield_between_jobs_without_cancelling_current_work',
    'worker_tests::takeover_lets_only_the_current_analysis_finish_before_the_next_task',
    'worker_tests::barriers_only_cancel_on_the_protective_transition',
    'worker_tests::late_private_replies_never_enter_a_new_request',
  ],
};

const desktop = {
  '原生模型选择和独立校验': [
    'agent_model::tests::native_model_limits_preserve_the_narrow_review_exception',
    'agent_model::tests::tool_catalog_matches_native_allowlist_and_both_provider_formats',
    'worker::tests::native_task_snapshot_routes_replies_work_reviews_and_both_learning_triggers',
    'worker::model_tests::completed_feedback_uses_the_task_model_without_any_reply_ticket',
  ],
};

function run(pkg, target, groups) {
  const selected = Object.values(groups).flat();
  assert.equal(new Set(selected).size, selected.length, pkg + ' has duplicate cases');
  const result = spawnSync('cargo', ['test', '--locked', '--offline', '-p', pkg, ...target,
    '--', '--exact', '--format', 'pretty', '--color', 'never', ...selected],
    { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
  if (result.error) throw result.error;
  process.stdout.write(result.stdout);
  assert.equal(result.status, 0, pkg + ' failed');
  const passed = [...result.stdout.matchAll(/^test (\S+) \.\.\. ok\r?$/gm)].map(m => m[1]);
  assert.deepEqual(passed.sort(), selected.sort(), pkg + ' has missing, ignored or unexpected cases');
  for (const [group, cases] of Object.entries(groups)) console.log('✓', group, cases.length);
  return passed.length;
}

const count = run('vesivo-core', ['--lib'], core)
  + run('vesivo-worker', ['--bin', 'vesivo-worker'], worker)
  + run('vesivo', ['--lib'], desktop);
console.log('Agent 行为基线通过', count, '项');
