// Only a closed, validated set of fields can enter the public JSON artifacts.
// Never include input values in exceptions, including JSON parser diagnostics.
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { trialVersions } from '../../tools/windows/stage.mjs';

const { binarySha256 } = JSON.parse(readFileSync(new URL('../../config/windows-assets.json', import.meta.url)));
const retired = [
  'desktop_profile_denied', 'service_self_stop', 'production_profile_ready', 'empty',
  'final_inventory_empty', 'service_unregistered', 'processes_exited', 'unregistered_local_only',
  'fixture_files_removed', 'desktop_accounts_removed',
];
const lifetime = ['shutdown', 'interrupt', 'reopen'];
export const checks = {
  service: ['other_start_denied', 'create', 'verify', 'clear', 'empty', ...lifetime, ...retired],
  desktop: [
    'other_start_denied', ...lifetime, 'desktop_window', 'desktop_snapshot', 'desktop_home',
    'desktop_shutdown', 'owner_released', 'auth_private', 'auth_isolated', 'auth_ipc_disabled',
    'auth_cleanup', 'launch_animation', 'launch_interactive', 'launch_reduced_motion',
    'power_lifecycle', 'tray_panel', 'focus_notification', ...retired,
  ],
  installer: [
    'install', 'profile_installing', 'profile_fresh', 'profile_redirect', 'profile_foreign', 'profile_blocked',
    'refuse_busy_image', 'profile_reopen', 'rollback_on_registration_conflict', 'profile_reopen',
    'interrupted_shortcut', 'damaged_predecessor_disabled', 'resume_previous', 'profile_reopen',
    'upgrade', 'profile_reopen', 'reject_downgrade', 'reject_unrelated_registry_entry',
    'repair_after_commit_with_empty_key', 'profile_reopen', 'register_second', 'profile_fresh',
    'profile_foreign', 'reject_unknown_inventory', 'repair_missing_file', 'profile_reopen',
    'profile_desktop', 'uninstalled_preserving_profiles', 'reinstall', 'profile_reopen',
    'profile_blocked', 'uninstalled_preserving_profiles',
  ],
};

function requireMatch(ok, field) {
  if (!ok) throw Error(`Windows receipt validation failed (${field}).`);
}
const matches = (value, re) => typeof value === 'string' && re.test(value);
function hash(value) {
  requireMatch(matches(value, /^[0-9a-f]{64}$/), 'SHA-256');
  return value;
}

export function verify(kind, commit, receipt, update) {
  requireMatch(Object.hasOwn(checks, kind) && matches(commit, /^[0-9a-f]{40}$/), 'source');
  requireMatch(matches(receipt?.os, /^Microsoft Windows NT 10\.0\.\d{4,6}\.\d{1,6}$/), 'Windows');
  const expected = {
    commit, os: receipt.os, status: 'passed', step: 'complete', checks: checks[kind],
    cleanup_errors: [], live_login: 'not_tested',
  };
  if (kind !== 'installer') {
    const profile = receipt.system_profile;
    requireMatch(['removed', 'absent', 'retained_by_windows_until_vm_disposal'].includes(profile), 'service profile');
    Object.assign(expected, {
      scope: 'offline_windows_' + kind, installer: 'not_tested', system_profile: profile,
      worker_sha256: hash(receipt.worker_sha256), probe_sha256: hash(receipt.probe_sha256),
      cli_sha256: binarySha256,
    });
    requireMatch(expected.worker_sha256 !== expected.probe_sha256, 'probe isolation');
    if (kind === 'desktop') expected.desktop_sha256 = hash(receipt.desktop_sha256);
    requireMatch(isDeepStrictEqual(receipt, expected), 'native checks');
    return { [kind]: expected };
  }

  const build = receipt.candidate?.build;
  requireMatch(matches(build, /^[1-9]\d{0,9}$/), 'build');
  const packageInfo = (version, input) => ({
    version, commit, build, platform: 'windows-x86_64', installer: `Vesivo-v${version}-windows-x86_64-setup.exe`,
    sha256: hash(input?.sha256), engineeringOnly: true, rehearsal: true, authenticode: false,
    onlineUpdates: false, published: false,
  });
  const previous = packageInfo(trialVersions[0], receipt.previous);
  const candidate = packageInfo(trialVersions[1], receipt.candidate);
  requireMatch(previous.sha256 !== candidate.sha256, 'distinct installers');
  Object.assign(expected, {
    previous, candidate, interactive_uac: 'not_tested', service_hives: 'windows_managed_on_disposable_runner',
  });
  requireMatch(isDeepStrictEqual(receipt, expected), 'installation lifecycle');
  requireMatch(Number.isSafeInteger(update?.bytes) && update.bytes > 0 && update.bytes <= 512 * 1024 * 1024, 'size');
  const signed = {
    ok: true, version: candidate.version, channel: 'release.json', platforms: ['darwin-aarch64', 'windows-x86_64'],
    installer: candidate.installer, bytes: update.bytes, sha256: candidate.sha256, signature: 'ephemeral-test',
    nativeVerified: true, onlineUpdates: false, installed: false, published: false,
  };
  requireMatch(isDeepStrictEqual(update, signed), 'shared release.json');
  return { installer: expected, update: signed };
}

if (import.meta.main) {
  const kind = process.argv[2];
  requireMatch(Object.hasOwn(checks, kind), 'job');
  function load(name) {
    try { return JSON.parse(readFileSync(join('.local', 'windows', 'receipts', name + '.json'), 'utf8')); }
    catch { throw Error('Missing or invalid Windows receipt.'); }
  }
  const verified = verify(kind, process.env.GITHUB_SHA, load(kind), kind === 'installer' ? load('update') : undefined);
  const out = join('evidence', 'windows');
  mkdirSync(out, { recursive: true });
  for (const [name, value] of Object.entries(verified)) {
    writeFileSync(join(out, name + '.json'), JSON.stringify(value, null, 2) + '\n', { flag: 'wx' });
  }
  const result = verified[kind];
  const summary = [
    `### Windows x64 · ${kind}`,
    `提交 ${result.commit} 已完成 ${result.checks.length} 步验收，测试清理未报告错误。`,
    kind === 'installer'
      ? `安装与跨平台 release.json 离线验签使用同一个工程包，SHA-256 为 ${verified.update.sha256}。`
      : result.system_profile === 'retained_by_windows_until_vm_disposal'
        ? '专用服务已注销，凭据清单为空。系统配置单元仍由 Windows 持有，随一次性虚拟机回收。'
        : '专用服务已注销，凭据清单为空，系统配置单元未残留。',
    '未使用真实登录或正式签名，未发布 Windows 版本。',
  ].join('\n\n') + '\n';
  console.log(summary);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, summary);
}
