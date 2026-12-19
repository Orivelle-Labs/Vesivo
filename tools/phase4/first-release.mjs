/** Local first-release ledger. Only --init writes a report. No signing, publishing or service calls. */
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual as equal } from 'node:util';
import { resolveVersion } from '../version.mjs';
import { ROOT, hash, releaseConfig } from './integrity.mjs';
import { assertSourceUnchanged } from './release.mjs';
import { ownedFile, owningJSON, selfSignedArtifact } from './acceptance.mjs';
import { privateProjectPath } from './self-signed-keychain.mjs';

const version = '1.0.0', tag = 'v' + version;
const requirements = {
  engineering: ['前端构建', '工作进程回归', '原生测试', '离线指南与许可'],
  clean_install: ['全新安装', '首次启动', '默认暂停', '退出与重启'],
  feishu: ['飞书授权与账号确认', '收信范围与排除', '私聊与群聊按最后发言混排', '免打扰群隐藏与本人被明确提及', '本人接管', '回复确认'],
  api_key: ['API Key 连接测试', '模型选择与调用', '重启后配置可用'],
  chatgpt_loopback: ['ChatGPT 浏览器登录', '本机回环回调', '模型选择与调用'],
  agent: ['会话起草与发送策略', '任务与日历', '文档引用', '记忆写入确认'],
  signing: ['应用与嵌套程序签名', '挂载的 DMG 内容', '更新归档与应用一致', '签名不符时拒绝安装'],
  update_schedule: ['启动检查', '每两小时检查', '后台下载', '关闭后重启保留偏好', '手动检查与下载', '仅提示更高的正式版本', '签名版本与清单一致'],
  update_recovery: ['取消下载', '安装中断恢复', '重启后数据与权限保持'],
  independent_review: ['独立复核源码', '独立复核最终签名产物'],
};

function identity(root) {
  const { commit, buildNumber, tag: currentTag } = resolveVersion(root);
  const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trim();
  if (git('rev-parse', '--is-shallow-repository') !== 'false') throw Error('Full Git history required');
  const candidate = { version, buildNumber, sourceCommit: commit, sourceTree: git('rev-parse', commit + '^{tree}'),
    architecture: 'arm64', updateMode: 'github' };
  const directory = `.local/first-release/${version}/${commit}`;
  return { candidate, currentTag, directory, report: directory + '/acceptance.json' };
}

function plan(candidate) {
  const cases = Object.entries(requirements).map(([id, checks]) => ({
    id, checks, status: 'not_run', receipt: id + '.json',
  }));
  return { schemaVersion: 1, scopeId: 'vesivo-first-release', candidate, run: null, cases };
}

// Each passed row needs its own local receipt. Offline build evidence is bound
// to the source. All other receipts also identify the same deliverable bytes.
export function receiptMatches(proof, id, candidate, binding) {
  return !!proof && Object.hasOwn(requirements, id) &&
    proof.schemaVersion === 1 && proof.scopeId === 'vesivo-first-release' && proof.caseId === id &&
    proof.status === 'passed' && proof.actual === true && proof.simulated === false &&
    equal(proof.candidate, candidate) && equal(proof.checks, requirements[id]) &&
    typeof proof.observed === 'string' && !!proof.observed.trim() &&
    (id === 'engineering' || (!!binding && equal(proof.binding, binding))) &&
    (id !== 'independent_review' || (proof.nonAuthor === true && proof.blockingOpen === 0));
}

async function artifacts(root, run, candidate, gate, errors) {
  if (typeof run !== 'string' || !/^[a-z0-9][a-z0-9-]{0,63}$/.test(run)) throw Error();
  const dir = '.local/phase4-self-signed/' + run, receipt = dir + '/artifact.json';
  const seal = owningJSON(root, receipt);
  if (!Object.entries(candidate).every(([key, value]) => seal[key] === value) ||
      seal.status !== 'self_signed_sealed_acceptance_pending' || seal.app?.path !== 'Vesivo.app' ||
      seal.dmg?.path !== `Vesivo-${version}-build${candidate.buildNumber}-arm64-self-signed.dmg` ||
      seal.keychain?.cleanupVerified !== true || seal.verificationAfterCleanup?.actual !== true ||
      seal.containerVerified?.actual !== true) throw Error();

  const dmg = dir + '/' + seal.dmg.path;
  const native = ownedFile(root, dir + '/Vesivo.app/Contents/MacOS/vesivo');
  const manifest = ownedFile(root, dir + '/Vesivo.app/Contents/Resources/resources/manifest.json');
  const github = '.local/github-release';
  // Use the updater's own versioned asset names and verifier once integrated.
  // Do not run assembleRelease here. It may generate a missing latest.json.
  const { releaseNames, repository, verifyUpdaterSignature } = await import('../github/release.mjs');
  const files = releaseNames(version);
  const file = name => ownedFile(root, github + '/' + name);
  const signature = readFileSync(file(files.signature), 'utf8').trim();
  const url = `https://github.com/${repository}/releases/download/${tag}/${files.update}`;
  if (!equal(readdirSync(join(root, github)).sort(), [...Object.values(files), 'latest.json'].sort()) ||
      !equal(owningJSON(root, github + '/latest.json'), { version, platforms: { 'darwin-aarch64': { url, signature } } })) throw Error();

  const bytes = readFileSync(native);
  const binding = {
    nativeSha256: hash(bytes), manifestSha256: hash(readFileSync(manifest)),
    dmgSha256: hash(readFileSync(file(files.macos))), updateSha256: hash(readFileSync(file(files.update))),
    signatureSha256: hash(readFileSync(file(files.signature))), latestSha256: hash(readFileSync(file('latest.json'))),
  };
  if (binding.nativeSha256 !== seal.appFiles?.find(x => x.path === 'Contents/MacOS/vesivo')?.sha256 ||
      binding.manifestSha256 !== seal.manifestSha256 || binding.dmgSha256 !== seal.dmg.sha256 ||
      binding.dmgSha256 !== hash(readFileSync(ownedFile(root, dmg)))) throw Error();
  if (gate) {
    const key = process.env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY;
    if (!key || !bytes.includes(Buffer.from(key))) throw Error();
    await verifyUpdaterSignature(file(files.update), signature, version, key);
    const artifact = { receipt, dmg, dmgSha256: binding.dmgSha256 };
    if (!selfSignedArtifact({ artifact }, releaseConfig(root), root, errors)) return null;
  }
  return binding;
}

export async function firstRelease(mode, root = ROOT) {
  if (!['--init', '--check', '--gate'].includes(mode)) throw Error('Use --init, --check or --gate');
  const { candidate, currentTag, directory, report } = identity(root);
  const expected = plan(candidate);
  if (mode === '--init') {
    mkdirSync(privateProjectPath(directory, root, { mustExist: false }), { recursive: true, mode: 0o700 });
    writeFileSync(join(root, report), JSON.stringify(expected, null, 2) + '\n', { flag: 'wx', mode: 0o600 });
  }
  const gate = mode === '--gate', errors = [], pending = [];
  const value = owningJSON(root, report);
  const { cases, run, ...header } = value;
  const { cases: rows, run: unused, ...expectedHeader } = expected;
  if (!equal(header, expectedHeader) || !Array.isArray(cases) || cases.length !== rows.length)
    errors.push('Invalid first-release header or case count');
  if (gate) {
    if (currentTag !== tag) errors.push('Expected the unique stable tag ' + tag + ' at HEAD');
    try { assertSourceUnchanged(candidate.sourceCommit, root); }
    catch { errors.push('Review the committed, clean source tree'); }
    if (!run) errors.push('Missing signed release run');
  }
  let binding = null;
  if (run !== null) {
    try { binding = await artifacts(root, run, candidate, gate, errors); }
    catch { errors.push('Cannot verify the signed release and GitHub updater assets for this candidate'); }
  }
  for (const row of rows) {
    const item = Array.isArray(cases) && cases.find(c => c?.id === row.id);
    if (!item || !equal({ ...item, status: row.status }, row) ||
        !['not_run', 'failed', 'skipped', 'passed'].includes(item.status)) {
      errors.push('Invalid or missing case: ' + row.id);
    } else if (item.status !== 'passed') {
      pending.push(row.id);
    } else {
      let proof;
      try { proof = owningJSON(root, directory + '/' + row.receipt); } catch { /* no private paths in diagnostics */ }
      if (!receiptMatches(proof, row.id, candidate, binding)) errors.push('Missing or mismatched receipt: ' + row.id);
    }
  }
  if (gate && pending.length) errors.push('Incomplete first-release checks');
  const ok = errors.length === 0;
  return { ok, gate, complete: gate && ok, report, candidate, currentTag, binding, pending, errors };
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  try {
    if (process.argv.length !== 3) throw Error();
    const result = await firstRelease(process.argv[2]);
    console.log(JSON.stringify(result, null, 2));
    process.exitCode = result.ok ? 0 : 1;
  } catch (error) {
    console.error(error.code === 'EEXIST' ? 'First-release ledger already exists' :
      'Cannot read first-release metadata or ledger. Use --init once, then --check or --gate.');
    process.exitCode = 1;
  }
}
