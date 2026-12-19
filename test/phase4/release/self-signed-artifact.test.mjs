import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { constants, cpSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inspectApp, verifySignature, pinnedSelfSignedCertificate, readPlist, inventory as releaseInventory } from '../../../tools/phase4/integrity.mjs';

const ROOT = realpathSync(fileURLToPath(new URL('../../../', import.meta.url)));
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
const SOURCE = '3fa33828f3efb61310f70201c153e1253a5c94e5';
const SOURCE_TREE = 'd6774ab414a235a0c60d5bc264acbdac49fcae17';
const SEALED = Object.freeze({
  nativeSha256: 'f32f83ead113cb1d8f6cfecee327b4599a517e78fa1b3e855fcc8eb391573ed9',
  manifestSha256: '75c4062fa8c1745afb4693fdc39fe24e226f73b5c5bcea6db1a8d4556e7de9b4',
  dmgSha256: '6e7851fce76b45fe994a02c80667d043b8c24a335f4e46e10f9b7e36d7238d64',
});
const artifactFile = process.env.VESIVO_SELF_SIGNED_ARTIFACT;
const samplesFile = process.env.VESIVO_SELF_SIGNED_NEGATIVE_SAMPLES;

function contained(root, path) {
  const target = resolve(root, path), rel = relative(root, target);
  assert.ok(rel && !rel.startsWith('..') && !rel.startsWith('/'), 'fixture path must remain below its declared directory');
  let current = root;
  for (const part of rel.split('/')) {
    current = join(current, part);
    assert.equal(lstatSync(current).isSymbolicLink(), false, 'fixture aliases are forbidden');
  }
  return target;
}

// Include directories and executable modes so copying cannot silently omit a
// resource or change a test's input into a different bundle.
function inventory(path, prefix = '') {
  const st = lstatSync(path);
  assert.equal(st.isSymbolicLink(), false, 'fixtures must not contain symlinks');
  if (st.isFile()) return [{ path: prefix, kind: 'file', mode: st.mode & 0o777, bytes: st.size, sha256: sha256(readFileSync(path)) }];
  assert.ok(st.isDirectory(), 'fixtures must contain ordinary files and directories');
  return [{ path: prefix, kind: 'directory', mode: st.mode & 0o777 }, ...readdirSync(path).sort().flatMap(name => inventory(join(path, name), prefix ? prefix + '/' + name : name))];
}

function machoLayout(bytes) {
  assert.ok(bytes.length >= 32);
  assert.equal(bytes.readUInt32LE(0), 0xfeedfacf, 'fixture must be a thin little-endian Mach-O 64');
  assert.equal(bytes.readUInt32LE(4), 0x0100000c, 'fixture must be arm64');
  const count = bytes.readUInt32LE(16), commandsEnd = 32 + bytes.readUInt32LE(20);
  assert.ok(commandsEnd <= bytes.length && count <= 4096);
  let cursor = 32, signature, text;
  for (let i = 0; i < count; i++) {
    assert.ok(cursor + 8 <= commandsEnd);
    const command = bytes.readUInt32LE(cursor), size = bytes.readUInt32LE(cursor + 4);
    assert.ok(size >= 8 && cursor + size <= commandsEnd);
    if (command === 0x1d) {
      assert.equal(signature, undefined, 'one LC_CODE_SIGNATURE is required');
      assert.ok(size >= 16);
      signature = { offset: bytes.readUInt32LE(cursor + 8), length: bytes.readUInt32LE(cursor + 12) };
      assert.ok(signature.offset >= commandsEnd && signature.offset + signature.length <= bytes.length);
    }
    if (command === 0x19) {
      assert.ok(size >= 72);
      const sectionCount = bytes.readUInt32LE(cursor + 64);
      assert.ok(72 + 80 * sectionCount <= size);
      for (let j = 0; j < sectionCount; j++) {
        const section = cursor + 72 + j * 80;
        const name = bytes.subarray(section, section + 16).toString('ascii').replace(/\0.*$/, '');
        const segment = bytes.subarray(section + 16, section + 32).toString('ascii').replace(/\0.*$/, '');
        if (name === '__text' && segment === '__TEXT') {
          assert.equal(text, undefined);
          text = { offset: bytes.readUInt32LE(section + 48), length: Number(bytes.readBigUInt64LE(section + 40)) };
          assert.ok(Number.isSafeInteger(text.length) && text.length > 0 && text.offset + text.length <= bytes.length);
        }
      }
    }
    cursor += size;
  }
  assert.equal(cursor, commandsEnd);
  assert.ok(signature && text && text.offset + text.length <= signature.offset);
  return { signature, text };
}

function signatureSlots(bytes, signature) {
  const start = signature.offset;
  assert.equal(bytes.readUInt32BE(start), 0xfade0cc0, 'embedded signature SuperBlob required');
  const length = bytes.readUInt32BE(start + 4), count = bytes.readUInt32BE(start + 8);
  assert.ok(length <= signature.length && length >= 12 && 12 + 8 * count <= length);
  const slots = new Map();
  for (let i = 0; i < count; i++) {
    const type = bytes.readUInt32BE(start + 12 + 8 * i), offset = start + bytes.readUInt32BE(start + 16 + 8 * i);
    assert.ok(offset >= start + 12 + 8 * count && offset + 8 <= start + length);
    const size = bytes.readUInt32BE(offset + 4);
    assert.ok(size >= 8 && offset + size <= start + length);
    assert.equal(slots.has(type), false);
    slots.set(type, { offset, length: size });
  }
  return slots;
}

// Apple CMS uses BER constructed indefinite lengths. This bounded locator only
// selects the byte to damage; the unchanged system codesign remains the verifier.
function asn1(bytes, offset, end, depth = 0) {
  assert.ok(offset + 2 <= end && depth < 32);
  const tag = bytes[offset], first = bytes[offset + 1];
  assert.notEqual(tag & 0x1f, 0x1f, 'controlled CMS uses single-tag ASN.1');
  if (first === 0x80) {
    assert.ok(tag & 0x20, 'indefinite lengths must be constructed');
    const content = offset + 2;
    for (let cursor = content; cursor + 2 <= end;) {
      if (bytes[cursor] === 0 && bytes[cursor + 1] === 0) return { tag, start: offset, content, end: cursor, next: cursor + 2, length: cursor - content };
      cursor = asn1(bytes, cursor, end, depth + 1).next;
    }
    assert.fail('unterminated BER value');
  }
  let length = first, header = offset + 2;
  if (first & 0x80) {
    const width = first & 0x7f;
    assert.ok(width > 0 && width <= 4 && header + width <= end);
    length = 0;
    for (let i = 0; i < width; i++) length = length * 256 + bytes[header++];
  }
  assert.ok(header + length <= end);
  return { tag, start: offset, content: header, end: header + length, next: header + length, length };
}

function children(bytes, parent) {
  const result = [];
  for (let cursor = parent.content; cursor < parent.end;) {
    const item = asn1(bytes, cursor, parent.end);
    result.push(item);
    cursor = item.next;
  }
  return result;
}

function cmsSignatureByte(bytes, layout) {
  const slots = signatureSlots(bytes, layout.signature), cms = slots.get(0x10000);
  assert.ok(cms, 'CMS signature slot required');
  assert.equal(bytes.readUInt32BE(cms.offset), 0xfade0b01);
  const contentInfo = asn1(bytes, cms.offset + 8, cms.offset + cms.length);
  assert.equal(contentInfo.tag, 0x30);
  assert.equal(contentInfo.next, cms.offset + cms.length);
  const fields = children(bytes, contentInfo);
  assert.equal(fields.length, 2);
  assert.equal(fields[0].tag, 0x06);
  assert.equal(fields[1].tag, 0xa0);
  const explicit = children(bytes, fields[1]);
  assert.equal(explicit.length, 1);
  assert.equal(explicit[0].tag, 0x30);
  const signedData = children(bytes, explicit[0]), signerSet = signedData.at(-1);
  assert.equal(signerSet.tag, 0x31);
  const signers = children(bytes, signerSet);
  assert.equal(signers.length, 1);
  assert.equal(signers[0].tag, 0x30);
  const signatures = children(bytes, signers[0]).filter(item => item.tag === 0x04);
  assert.equal(signatures.length, 1, 'select signerInfo signature OCTET, never the certificate or ASN.1 headers');
  assert.ok(signatures[0].length >= 64);
  return signatures[0].content + Math.floor(signatures[0].length / 2);
}

function oneByteChange(path, offset) {
  const before = readFileSync(path), after = Buffer.from(before);
  assert.ok(Number.isSafeInteger(offset) && offset >= 0 && offset < before.length);
  after[offset] ^= 1;
  writeFileSync(path, after);
  assert.equal(after.length, before.length);
  assert.ok(before.subarray(0, offset).equals(after.subarray(0, offset)));
  assert.ok(before.subarray(offset + 1).equals(after.subarray(offset + 1)));
  assert.notEqual(sha256(before), sha256(after));
  return { offset, beforeSha256: sha256(before), afterSha256: sha256(after), changedBytes: 1 };
}

function dmgPayloadByte(bytes) {
  const trailer = bytes.length - 512;
  assert.ok(trailer > 0);
  assert.equal(bytes.subarray(trailer, trailer + 4).toString('ascii'), 'koly', 'UDIF trailer required');
  const offset = Number(bytes.readBigUInt64BE(trailer + 24)), length = Number(bytes.readBigUInt64BE(trailer + 32));
  assert.ok(Number.isSafeInteger(offset) && Number.isSafeInteger(length) && length > 0 && offset + length <= trailer);
  return offset + Math.floor(length / 2);
}

function changedFiles(before, after) {
  assert.deepEqual(before.map(({ sha256, bytes, ...item }) => item), after.map(({ sha256, bytes, ...item }) => item));
  return before.filter((item, i) => item.sha256 !== after[i].sha256).map(item => item.path);
}

function releaseTree(app) {
  const tree = releaseInventory(app);
  return { files: [...tree.files].map(([path, item]) => ({ path, ...item })), directories: [...tree.directories].sort() };
}

test('sealed self-signed candidate passes unchanged strict checks and rejects static copy mutations', {
  skip: artifactFile ? false : 'requires the explicitly supplied actual sealed artifact; no synthetic acceptance',
}, async t => {
  assert.equal(process.platform, 'darwin');
  assert.equal(process.arch, 'arm64');
  assert.ok(samplesFile, 'the explicitly supplied real unsigned/ad-hoc samples are required');
  const sourceDirectory = dirname(resolve(artifactFile)), samplesDirectory = dirname(resolve(samplesFile));
  const sourceArtifact = JSON.parse(readFileSync(artifactFile));
  assert.equal(sourceArtifact.schemaVersion, 1);
  assert.equal(sourceArtifact.phase, 4);
  assert.equal(sourceArtifact.scopeId, 'phase4-self-signed-20261125');
  assert.equal(sourceArtifact.status, 'self_signed_sealed_acceptance_pending');
  assert.equal(sourceArtifact.readyForPublicDistribution, false);
  assert.equal(sourceArtifact.sourceCommit, SOURCE);
  assert.equal(sourceArtifact.sourceTree, SOURCE_TREE);
  assert.equal(sourceArtifact.keychain.cleanupVerified, true);
  assert.equal(sourceArtifact.verificationAfterCleanup.actual, true);
  assert.equal(sourceArtifact.verificationAfterCleanup.policy, 'unchanged_strict_codesign');
  assert.equal(sourceArtifact.notarization.performed, false);
  assert.equal(sourceArtifact.app.path, 'Vesivo.app');
  assert.equal(sourceArtifact.dmg.path, 'Vesivo-1.0.0-build2-arm64-self-signed.dmg');
  assert.equal(sourceArtifact.manifestSha256, SEALED.manifestSha256);
  assert.equal(sourceArtifact.dmg.sha256, SEALED.dmgSha256);
  assert.deepEqual(sourceArtifact.signing, pinnedSelfSignedCertificate(ROOT));
  const sourceApp = contained(sourceDirectory, sourceArtifact.app.path);
  const sourceDmg = contained(sourceDirectory, sourceArtifact.dmg.path);
  const originalAppTree = releaseTree(sourceApp);
  assert.deepEqual(originalAppTree, { files: sourceArtifact.appFiles, directories: sourceArtifact.appDirectories });
  assert.equal(originalAppTree.files.find(item => item.path === 'Contents/MacOS/vesivo').sha256, SEALED.nativeSha256);
  assert.equal(sha256(readFileSync(sourceDmg)), SEALED.dmgSha256);
  const sourceMetadata = new Map(['artifact.json', 'build-manifest.json', 'post-cleanup-app-verification.json', 'post-cleanup-dmg-verification.json'].map(name => {
    const path = contained(sourceDirectory, name);
    return [path, sha256(readFileSync(path))];
  }));
  assert.equal(sourceMetadata.get(join(sourceDirectory, 'build-manifest.json')), SEALED.manifestSha256);
  const ownerApp = JSON.parse(readFileSync(join(sourceDirectory, 'post-cleanup-app-verification.json')));
  const ownerDmg = JSON.parse(readFileSync(join(sourceDirectory, 'post-cleanup-dmg-verification.json')));
  assert.equal(ownerApp.ok, true);
  assert.equal(ownerApp.signatures.length, 3);
  assert.ok(ownerApp.signatures.every(item => item.ok));
  assert.equal(ownerDmg.ok, true);

  const samples = JSON.parse(readFileSync(samplesFile));
  assert.equal(samples.schemaVersion, 1);
  assert.equal(samples.targetExecuted, false);
  const sourceAdhoc = contained(samplesDirectory, 'linker-ad-hoc');
  const sourceUnsigned = contained(samplesDirectory, 'unsigned-mach-o');
  assert.equal(resolve(samples.adHoc.path), sourceAdhoc);
  assert.equal(resolve(samples.unsigned.path), sourceUnsigned);
  assert.equal(sha256(readFileSync(sourceAdhoc)), samples.adHoc.sha256);
  assert.equal(sha256(readFileSync(sourceUnsigned)), samples.unsigned.sha256);
  const sourceSamplesHash = sha256(readFileSync(samplesFile));

  mkdirSync(join(ROOT, '.local/phase4-artifact-static'), { recursive: true, mode: 0o700 });
  const run = mkdtempSync(join(ROOT, '.local/phase4-artifact-static/candidate-01-'));
  const copy = (source, name) => {
    const target = join(run, name);
    cpSync(source, target, { recursive: true, errorOnExist: true, force: false, mode: constants.COPYFILE_FICLONE });
    assert.deepEqual(inventory(target), inventory(source), 'copies must preserve all bytes, paths and modes');
    return target;
  };
  const app = copy(sourceApp, 'original.app'), dmg = copy(sourceDmg, 'original.dmg');
  const native = join(app, 'Contents/MacOS/vesivo');
  const adhoc = copy(sourceAdhoc, 'linker-ad-hoc'), unsigned = copy(sourceUnsigned, 'unsigned-mach-o');
  for (const path of sourceMetadata.keys()) copy(path, path.slice(path.lastIndexOf('/') + 1));
  copy(resolve(samplesFile), 'samples.json');
  const trustedManifest = readFileSync(join(run, 'build-manifest.json'), 'utf8');
  const options = { trustedManifest, expectedSourceCommit: SOURCE, supplementHashes: sourceArtifact.supplementHashes, root: ROOT };
  const common = { ...sourceArtifact.signing, identifier: sourceArtifact.bundleIdentifier, entitlements: readPlist(join(ROOT, 'src-tauri/entitlements/main.plist')), runtime: true, root: ROOT };
  const dmgOptions = { ...common, identifier: sourceArtifact.bundleIdentifier + '.dmg', entitlements: {}, runtime: false };
  const osVersion = spawnSync('/usr/bin/sw_vers', ['-productVersion'], { encoding: 'utf8', timeout: 30000 });
  assert.equal(osVersion.status, 0);
  const receipt = {
    schemaVersion: 1, phase: 4, scopeId: sourceArtifact.scopeId,
    evidenceType: 'non_author_actual_static_signed_artifact_review',
    actual: true, simulated: false, nonAuthor: true, status: 'running', blockingOpen: 0,
    sourceCommit: SOURCE, sourceTree: sourceArtifact.sourceTree, ...SEALED,
    signing: sourceArtifact.signing, policy: 'unchanged_strict_codesign',
    environment: { platform: process.platform, architecture: process.arch, macOS: osVersion.stdout.trim(), node: process.version, requiredExecutionPermission: 'normal macOS trust-service access via require_escalated' },
    sourceHashes: Object.fromEntries(['tools/phase4/integrity.mjs', 'config/release.json', 'src-tauri/entitlements/main.plist', 'src-tauri/entitlements/node.plist', 'src-tauri/entitlements/cli.plist', 'test/phase4/release/self-signed-artifact.test.mjs'].map(path => [path, sha256(readFileSync(join(ROOT, path)))])),
    ownerReceipts: [...sourceMetadata].map(([path, digest]) => ({ path: path.slice(path.lastIndexOf('/') + 1), sha256: digest })),
    ownerTemporaryKeychainCleanupConfirmed: true,
    appFileCount: originalAppTree.files.length, appDirectoryCount: originalAppTree.directories.length,
    appFilesSha256: sha256(Buffer.from(JSON.stringify(originalAppTree.files))),
    samples: { adHocSha256: samples.adHoc.sha256, unsignedSha256: samples.unsigned.sha256 },
    actions: { targetExecutions: 0, signingOperations: 0, keychainOperations: 0, trustChanges: 0, mounts: 0, installs: 0, privateMaterialReads: 0, modelOrFeishuCalls: 0 },
    cases: [],
    limitations: ['Static read-only signature/source/tamper checks only.', 'No GUI or resource execution, clean installation, credential access, API/Codex, Feishu, upgrade, sleep or lifecycle acceptance.', 'No Apple notarization or default Gatekeeper acceptance claim.', 'C-authored test source requires primary/A review; this record is not independent review of its own test implementation.'],
  };
  const save = () => writeFileSync(join(run, 'results.json'), JSON.stringify(receipt, null, 2) + '\n', { mode: 0o600 });
  save();
  t.diagnostic('Retained receipt: ' + relative(ROOT, join(run, 'results.json')));
  t.after(() => {
    try {
      assert.deepEqual(releaseTree(sourceApp), originalAppTree);
      assert.deepEqual(releaseTree(app), originalAppTree);
      assert.equal(sha256(readFileSync(sourceDmg)), SEALED.dmgSha256);
      assert.equal(sha256(readFileSync(dmg)), SEALED.dmgSha256);
      for (const [path, digest] of sourceMetadata) assert.equal(sha256(readFileSync(path)), digest);
      assert.equal(sha256(readFileSync(sourceAdhoc)), samples.adHoc.sha256);
      assert.equal(sha256(readFileSync(sourceUnsigned)), samples.unsigned.sha256);
      assert.equal(sha256(readFileSync(samplesFile)), sourceSamplesHash);
      receipt.originalInputsUnchanged = true;
    } catch (error) {
      receipt.firstFailure ??= { case: 'original-input-immutability', message: error.message };
      throw error;
    } finally {
      receipt.status = !receipt.firstFailure && receipt.cases.length === 13 ? 'passed' : 'failed';
      receipt.blockingOpen = receipt.status === 'passed' ? 0 : 1;
      receipt.completedAt = new Date().toISOString();
      save();
    }
  });
  async function runCase(name, expectedAccepted, execute) {
    await t.test(name, () => {
      try {
        const { result, mutation, targetSha256, assertions = () => {} } = execute();
        const summary = { ok: result.ok, errors: result.errors, ...(result.signatures ? { signatures: result.signatures, resourceCount: result.resourceCount, manifestSha256: result.manifestSha256 } : { kind: result.kind, identifier: result.identifier, runtime: result.runtime, entitlements: result.entitlements }) };
        receipt.cases.push({ name, expectedAccepted, actualAccepted: result.ok, outcome: result.ok === expectedAccepted ? 'passed' : 'failed', targetSha256, ...(mutation ? { mutation } : {}), result: summary });
        save();
        assert.equal(result.ok, expectedAccepted, name + ': ' + JSON.stringify(result.errors));
        assert.ok(Array.isArray(result.errors));
        if (expectedAccepted) assert.deepEqual(result.errors, []);
        else assert.ok(result.errors.length > 0);
        assertions(result);
      } catch (error) {
        const item = receipt.cases.find(item => item.name === name);
        if (item) item.outcome = 'failed';
        else receipt.cases.push({ name, expectedAccepted, outcome: 'failed', setupOrHelperError: error.message });
        receipt.firstFailure ??= { case: name, message: error.message };
        save();
        throw error;
      }
    });
    assert.equal(receipt.firstFailure, undefined, 'first unexpected failure retained; do not continue or overwrite');
  }

  await runCase('original App strict signature and trusted inventory', true, () => ({
    result: inspectApp(app, options), targetSha256: SEALED.nativeSha256,
    assertions: result => {
      assert.deepEqual(result.files, sourceArtifact.appFiles);
      assert.equal(result.signatures.length, 3);
      assert.ok(result.signatures.every(item => item.ok));
    },
  }));
  await runCase('original native Mach-O strict signature', true, () => ({ result: verifySignature(native, common), targetSha256: sha256(readFileSync(native)) }));
  await runCase('original sealed DMG strict signature', true, () => ({ result: verifySignature(dmg, dmgOptions), targetSha256: sha256(readFileSync(dmg)) }));
  await runCase('changed executable code page with original signature blob', false, () => {
    const target = copy(native, 'changed-code-page'), before = readFileSync(target), layout = machoLayout(before);
    const mutation = oneByteChange(target, layout.text.offset + Math.floor(layout.text.length / 2)), after = readFileSync(target);
    assert.ok(before.subarray(layout.signature.offset, layout.signature.offset + layout.signature.length).equals(after.subarray(layout.signature.offset, layout.signature.offset + layout.signature.length)));
    return { result: verifySignature(target, common), mutation, targetSha256: sha256(after), assertions: result => assert.ok(result.errors.includes('Code signature validation failed')) };
  });
  await runCase('changed CMS signer signature with original code directory', false, () => {
    const target = copy(native, 'changed-cms-signature'), before = readFileSync(target), layout = machoLayout(before), codeDirectory = signatureSlots(before, layout.signature).get(0);
    assert.ok(codeDirectory);
    const mutation = oneByteChange(target, cmsSignatureByte(before, layout)), after = readFileSync(target);
    assert.ok(before.subarray(codeDirectory.offset, codeDirectory.offset + codeDirectory.length).equals(after.subarray(codeDirectory.offset, codeDirectory.offset + codeDirectory.length)));
    return { result: verifySignature(target, common), mutation, targetSha256: sha256(after), assertions: result => assert.ok(result.errors.includes('Code signature validation failed')) };
  });
  await runCase('changed valid Info.plist is rejected by strict app signature', false, () => {
    const target = copy(app, 'changed-info.app'), before = inventory(target), path = join(target, 'Contents/Info.plist'), old = readPlist(path), beforeHash = sha256(readFileSync(path));
    assert.equal(old.VesivoIntegrityMutation, undefined);
    const change = spawnSync('/usr/bin/plutil', ['-insert', 'VesivoIntegrityMutation', '-string', 'changed', path], { encoding: 'utf8', timeout: 30000 });
    assert.equal(change.status, 0);
    assert.deepEqual(readPlist(path), { ...old, VesivoIntegrityMutation: 'changed' });
    assert.deepEqual(changedFiles(before, inventory(target)), ['Contents/Info.plist']);
    const result = inspectApp(target, options);
    return { result, mutation: { changedPath: 'Contents/Info.plist', validPlist: true, beforeSha256: beforeHash, afterSha256: sha256(readFileSync(path)) }, targetSha256: sha256(readFileSync(path)), assertions: r => assert.ok(r.signatures.at(-1).errors.includes('Code signature validation failed')) };
  });
  await runCase('changed sealed guide resource is rejected by strict app signature', false, () => {
    const target = copy(app, 'changed-resource.app'), before = inventory(target), path = 'Contents/Resources/Vesivo-Guide.md';
    const mutation = { changedPath: path, ...oneByteChange(join(target, path), 0) };
    assert.deepEqual(changedFiles(before, inventory(target)), [path]);
    return { result: inspectApp(target, options), mutation, targetSha256: mutation.afterSha256, assertions: result => {
      assert.ok(result.errors.includes('Release guide or notices differ from reviewed source'));
      assert.ok(result.signatures.at(-1).errors.includes('Code signature validation failed'));
    } };
  });
  await runCase('changed DMG data fork is rejected by strict container signature', false, () => {
    const target = copy(dmg, 'changed-container.dmg'), mutation = oneByteChange(target, dmgPayloadByte(readFileSync(target)));
    return { result: verifySignature(target, dmgOptions), mutation, targetSha256: mutation.afterSha256, assertions: result => assert.ok(result.errors.includes('Code signature validation failed')) };
  });
  await runCase('wrong identifier with original signed bytes and both correct pins', false, () => ({ result: verifySignature(native, { ...common, identifier: common.identifier + '.wrong' }), targetSha256: SEALED.nativeSha256, assertions: result => assert.ok(result.errors.includes('Signature identifier binding mismatch')) }));
  for (const name of ['certificateSha256', 'certificateSha1']) await runCase('wrong ' + name + ' with original signed bytes and correct identifier', false, () => {
    const wrong = (common[name][0] === '0' ? '1' : '0') + common[name].slice(1);
    return { result: verifySignature(native, { ...common, [name]: wrong }), targetSha256: SEALED.nativeSha256, assertions: result => assert.ok(result.errors.includes(name === 'certificateSha256' ? 'Embedded self-signed identity or purpose differs' : 'Signing certificate fingerprint mismatch')) };
  });
  await runCase('real linker ad-hoc has no accepted fixed certificate', false, () => ({ result: verifySignature(adhoc, { ...common, identifier: samples.adHoc.identifier, runtime: false }), targetSha256: samples.adHoc.sha256, assertions: result => {
    assert.ok(result.errors.includes('Certificate signature required; ad-hoc is not a self-signed certificate'));
    assert.ok(result.errors.includes('Embedded certificate missing'));
  } }));
  await runCase('real unsigned Mach-O has no accepted fixed certificate', false, () => ({ result: verifySignature(unsigned, { ...common, runtime: false }), targetSha256: samples.unsigned.sha256, assertions: result => {
    assert.ok(result.errors.includes('Code signature validation failed'));
    assert.ok(result.errors.includes('Embedded certificate missing'));
  } }));
});
