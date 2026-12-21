import { execFileSync } from "node:child_process";
import { createHash, createPublicKey, verify } from "node:crypto";
import { createReadStream } from "node:fs";
import { lstat, mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { isDeepStrictEqual } from "node:util";
import frozenTransition from './transition-receipt.json' with {type: 'json'};
import firstV5 from './first-v5-receipt.json' with {type: 'json'};
const versionPattern =
  /^(0|[1-9][0-9]{0,9})\.(0|[1-9][0-9]{0,9})\.(0|[1-9][0-9]{0,9})$/;


export function releaseVersion(tag) {
  const version = tag?.startsWith("v") && tag.slice(1);
  if (!version || !versionPattern.test(version)) {
    throw new Error("Expected a release tag of the form vMAJOR.MINOR.PATCH.");
  }
  return version;
}

export const repository = 'Orivelle-Labs/Vesivo';
export const endpoint = 'https://github.com/' + repository + '/releases/latest/download/latest.json';
export function releaseNames(version) {
  const stem = 'Vesivo-v' + version + '-macos-arm64';
  const update = stem + '.app.tar.gz';
  return {macos: stem + '.dmg', update, signature: update + '.sig'};
}

async function digest(file) {
  const stat = await lstat(file);
  if (!stat.isFile() || stat.nlink !== 1 || !stat.size) throw Error('Expected a nonempty release file');
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return {bytes: stat.size, sha256: hash.digest('hex')};
}

function decodeBase64(value) {
  const bytes = Buffer.from(value, "base64");
  if (!bytes.length || bytes.toString("base64") !== value) {
    throw new Error("Invalid release signing format.");
  }
  return bytes;
}

export function updaterPublicKey(value) {
  const lines = decodeBase64(value ?? "")
    .toString("utf8")
    .trimEnd()
    .split("\n");
  if (lines.length !== 2 || !lines[0].startsWith("untrusted comment: ")) {
    throw new Error(
      "VESIVO_RELEASE_UPDATER_PUBLIC_KEY must contain the Tauri .key.pub text.",
    );
  }
  const bytes = decodeBase64(lines[1]);
  if (bytes.length !== 42 || bytes.toString("ascii", 0, 2) !== "Ed") {
    throw new Error("Invalid Minisign public key.");
  }
  return bytes;
}

export async function verifyUpdaterSignature(
  filename,
  signature,
  version,
  publicKey,
) {
  const key = updaterPublicKey(publicKey);
  const lines = decodeBase64(signature).toString("utf8").trimEnd().split("\n");
  const prefix = "trusted comment: ";
  if (lines.length !== 4 || !lines[2].startsWith(prefix)) {
    throw new Error("Invalid Tauri updater signature.");
  }
  const comment = lines[2].slice(prefix.length);
  const packet = decodeBase64(lines[1]);
  const global = decodeBase64(lines[3]);
  const versionFields = comment
    .split("\t")
    .filter((field) => field.startsWith("version:"));
  if (
    packet.length !== 74 ||
    packet.toString("ascii", 0, 2) !== "ED" ||
    !packet.subarray(2, 10).equals(key.subarray(2, 10)) ||
    global.length !== 64 ||
    versionFields.length !== 1 ||
    versionFields[0] !== "version:" + version
  ) {
    throw new Error(
      "The updater signature must match the configured key and release version.",
    );
  }
  const file = await lstat(filename);
  if (!file.isFile() || file.size === 0 || file.size > 512 * 1024 * 1024) {
    throw new Error("Invalid updater package size.");
  }
  const hash = createHash("blake2b512");
  for await (const chunk of createReadStream(filename)) hash.update(chunk);
  const verifyKey = createPublicKey({
    key: Buffer.concat([
      Buffer.from("302a300506032b6570032100", "hex"),
      key.subarray(10),
    ]),
    format: "der",
    type: "spki",
  });
  const payload = packet.subarray(10);
  if (
    !verify(null, hash.digest(), verifyKey, payload) ||
    !verify(
      null,
      Buffer.concat([payload, Buffer.from(comment)]),
      verifyKey,
      global,
    )
  ) {
    throw new Error(
      "The updater package or trusted version signature is invalid.",
    );
  }
}

const transitionTag = 'v1.1.0';
const legacyChannel = 'latest.json';
const currentChannel = 'release.json';

function channelFor(tag) {
  return olderVersion(tag, 'v1.2.0') ? legacyChannel : currentChannel;
}

// The first v5 release is the floor for the installed v5 upgrade path.
export function assertReleaseChannel(tag) {
  if (!olderVersion(firstV5.tag,tag))
    throw Error('Expected a stable version newer than the first v5 release');
}

function checkedCommit(commit) {
  if (typeof commit !== 'string' || !/^[0-9a-f]{40}$/.test(commit))
    throw Error('Expected the exact release source commit.');
  return commit;
}

async function checkedFile(filename, max) {
  const info = await lstat(filename);
  if (!info.isFile() || info.nlink !== 1 || !info.size || info.size > max)
    throw Error('Invalid release signature or manifest file');
  return readFile(filename);
}

async function transitionBytes(bridge, publicKey) {
  if (!bridge?.directory || !bridge.receipt || !bridge.commit)
    throw Error('Missing verified T receipt and transition release files');
  if (!(await lstat(bridge.directory)).isDirectory()) throw Error('Invalid transition directory');
  const verified = await transitionReceipt(bridge.directory, bridge.commit, publicKey);
  if (!isDeepStrictEqual(verified, bridge.receipt))
    throw Error('Published transition assets differ from the frozen T receipt');
  return decodeBase64(verified.latestBase64);
}

async function releaseSet(directory, tag, publicKey, bridge, readOnly) {
  const version = releaseVersion(tag);
  const files = releaseNames(version);
  const required = Object.values(files);
  const channel = channelFor(tag);
  const permitted = new Set([...required,legacyChannel,channel]);
  const entries = await readdir(directory);
  if (entries.some(file=>!permitted.has(file)) || required.some(file=>!entries.includes(file))
      || (readOnly && entries.length !== permitted.size))
    throw Error('Missing or unexpected release file');
  const signature = (await checkedFile(path.join(directory,files.signature),16384)).toString('utf8').trim();
  await verifyUpdaterSignature(path.join(directory, files.update), signature, version, publicKey);
  const url = 'https://github.com/' + repository + '/releases/download/' + tag + '/' + files.update;
  const manifest = {version, platforms: {'darwin-aarch64': {url,signature}}};
  const bytes = Buffer.from(JSON.stringify(manifest,null,2)+'\n');
  const channels = new Map([[channel,bytes]]);
  if (channel === currentChannel)
    channels.set(legacyChannel, await transitionBytes(bridge, publicKey));

  // Inspect every existing entry before writing either manifest. A draft can
  // resume, but a changed or missing published T file must never be rebuilt.
  for (const [name,expected] of channels) {
    if (entries.includes(name)) {
      const actual = await checkedFile(path.join(directory,name),65536);
      if (!actual.equals(expected)) throw Error('Manifest differs from the verified release');
    }
  }
  for (const [name,expected] of channels) {
    if (!entries.includes(name)) await writeFile(path.join(directory,name),expected,{flag:'wx'});
  }
  const assets = await Promise.all([...permitted].sort().map(async name => ({
    name,...await digest(path.join(directory,name))
  })));
  return {assets, channels};
}

export async function assembleRelease(directory, tag, publicKey, bridge) {
  return (await releaseSet(directory, tag, publicKey, bridge, false)).assets;
}

export async function transitionReceipt(directory, commit, publicKey) {
  const {assets,channels} = await releaseSet(directory, transitionTag, publicKey, undefined, true);
  return {
    schemaVersion: 1, repository, tag: transitionTag, sourceCommit: checkedCommit(commit),
    updaterKeySha256: createHash('sha256').update(updaterPublicKey(publicKey)).digest('hex'),
    assets, latestBase64:channels.get(legacyChannel).toString('base64')
  };
}

// The public tag receipt was reproduced independently from all four released
// files. Never derive this pin from a candidate, a draft or a runner variable.
function pinnedTransition(directory) {
  return {directory, commit:frozenTransition.sourceCommit, receipt:structuredClone(frozenTransition)};
}

export async function verifiedTransition(directory, publicKey) {
  const bridge = pinnedTransition(directory);
  await transitionBytes(bridge,publicKey);
  return bridge;
}

export async function verifiedPredecessor(directory, publicKey, bridge, predecessor) {
  const {assets} = await releaseSet(directory,predecessor.tag,publicKey,bridge,true);
  if (!isDeepStrictEqual(assets,predecessor.assets))
    throw Error('Published installer assets differ from the verified release receipt');
}

export function releaseDigest(tag, commit, transition, assets, predecessor) {
  const proof = {tag, commit:checkedCommit(commit), transition, assets, predecessor};
  return createHash('sha256').update(JSON.stringify(proof)).digest('hex');
}

// Bind the signing step, native checks and final upload to the same bytes.
// After assembly the jobs only verify. Missing manifests are never repaired.
async function checkedRelease(directory, tag, commit, publicKey, predecessor) {
  assertReleaseChannel(tag);
  const bridge = pinnedTransition('.local/transition-release');
  const {assets} = await releaseSet(directory,tag,publicKey,bridge,true);
  await verifiedPredecessor('.local/previous-release',publicKey,bridge,predecessor);
  const fingerprint = releaseDigest(tag,commit,bridge.receipt,assets,predecessor);
  return {assets, bridge, fingerprint};
}

function matchesPublished(release, tag, assets) {
  return release?.tag_name === tag && release.draft === false && release.prerelease === false
    && Array.isArray(release.assets) && release.assets.length === assets.length
    && assets.every(local => release.assets.some(remote =>
      remote.name === local.name && assetMatches(remote,local)));
}

// Also used offline with independent snapshots of the tagged release, global
// latest release, both manifest downloads, and the preserved T release.
export async function verifyPublishedRelease({directory,tag,commit,publicKey,bridge}, observed) {
  const {assets,channels} = await releaseSet(directory,tag,publicKey,bridge,true);
  if (observed.commit !== checkedCommit(commit)
      || !matchesPublished(observed.tagged,tag,assets)
      || !matchesPublished(observed.latest,tag,assets)
      || observed.latest.id !== observed.tagged.id)
    throw Error('Published tag or assets do not match the verified release.');
  for (const [name,actual] of [[legacyChannel, observed.globalManifest],[channelFor(tag), observed.taggedManifest]]) {
    if (!Buffer.isBuffer(actual) || !channels.get(name).equals(actual))
      throw Error('Published channel bytes differ from the verified manifest.');
  }
  if (channelFor(tag) === currentChannel
      && (observed.transitionCommit !== bridge.commit
          || !matchesPublished(observed.transition,transitionTag,bridge.receipt.assets)))
    throw Error('The original T tag, archive and manifests must remain available.');
  return tag === transitionTag ? transitionReceipt(directory,commit,publicKey) : {tag, assets};
}

function gh(args) {
  return execFileSync("gh", args, {
    encoding: "utf8",
    timeout: 180_000,
    maxBuffer: 4 * 1024 * 1024,
  });
}

function api(endpoint) {
  return JSON.parse(gh(["api", endpoint]));
}

// Exercise the public URLs used by installed clients. No auth token is
// forwarded to curl or to the release CDN.
function download(url, limit, file) {
  return execFileSync('curl', [
    '--disable','--fail','--silent','--show-error','--location',
    '--proto','=https','--proto-redir','=https','--retry','3','--max-time','240',
    '--max-filesize',String(limit),...(file ? ['--output',file] : []),url
  ], {maxBuffer:65536, timeout:300000, env:{PATH:process.env.PATH}});
}

async function fetchPinned(directory, receipt) {
  await mkdir(directory,{mode:0o700});
  const names = new Set([...Object.values(releaseNames(releaseVersion(receipt.tag))),legacyChannel,channelFor(receipt.tag)]);
  for (const name of names) {
    const size = receipt.assets.find(asset=>asset.name===name)?.bytes;
    if (!Number.isSafeInteger(size) || size<1) throw Error('Invalid release receipt');
    download('https://github.com/'+repository+'/releases/download/'+receipt.tag+'/'+name,
      size,path.join(directory,name));
  }
}

async function fetchTransition(publicKey, predecessor) {
  const fingerprint = createHash('sha256').update(updaterPublicKey(publicKey)).digest('hex');
  if (fingerprint!==frozenTransition.updaterKeySha256)
    throw Error('The configured updater key differs from the v1.1.0 receipt');
  const directory = '.local/transition-release';
  await mkdir('.local',{recursive:true,mode:0o700});
  await fetchPinned(directory,frozenTransition);
  const bridge = await verifiedTransition(directory,publicKey);
  await fetchPinned('.local/previous-release',predecessor);
  await verifiedPredecessor('.local/previous-release',publicKey,bridge,predecessor);
  assertLegacyEndpoint(bridge);
  console.log('Verified signed',transitionTag,'and',predecessor.tag,'releases and public latest.json');
}

function assertLegacyEndpoint(bridge) {
  if (!download(endpoint,65536).equals(decodeBase64(bridge.receipt.latestBase64)))
    throw Error('Public latest.json differs from the frozen T receipt');
}

function observeTransition(repo) {
  return {
    transitionCommit:api(repo+'/commits/'+transitionTag).sha,
    transition:api(repo+'/releases/tags/'+transitionTag)
  };
}

function checkPinnedRelease(repo, predecessor) {
  const published = api(repo+'/releases/tags/'+predecessor.tag);
  if (api(repo+'/commits/'+predecessor.tag).sha !== predecessor.sourceCommit
      || !matchesPublished(published,predecessor.tag,predecessor.assets))
    throw Error('Expected the original signed '+predecessor.tag+' release');
  return published;
}

function checkPredecessor(repo, tag, bridge, predecessor) {
  const latest = api(repo+'/releases/latest');
  if (latest?.tag_name===tag) throw Error('A published release already exists for this tag.');
  if (!olderVersion(latest.tag_name,tag))
    throw Error('The release tag must be newer than the current stable release.');
  const {transitionCommit,transition} = observeTransition(repo);
  if (transitionCommit!==bridge.commit || !matchesPublished(transition,transitionTag,bridge.receipt.assets))
    throw Error('Expected the original signed v1.1.0 release');
  if (latest.id!==checkPinnedRelease(repo,predecessor).id || !matchesPublished(latest,predecessor.tag,predecessor.assets))
    throw Error('Expected the original signed '+predecessor.tag+' release as Latest');
  assertLegacyEndpoint(bridge);
}

export function olderVersion(left, right) {
  const a = releaseVersion(left).split(".").map(Number);
  const b = releaseVersion(right).split(".").map(Number);
  const changed = a.findIndex((component, index) => component !== b[index]);
  return changed >= 0 && a[changed] < b[changed];
}

function isDraft(release, tag) {
  return (
    release.tag_name === tag &&
    release.draft === true &&
    release.prerelease === false
  );
}

function assetMatches(remote, local) {
  return (
    remote.state === "uploaded" &&
    remote.size === local.bytes &&
    remote.digest === "sha256:" + local.sha256
  );
}

async function publishRelease(directory, tag, commit, publicKey, expectedDigest, predecessor) {
  const {assets,bridge,fingerprint} = await checkedRelease(directory,tag,commit,publicKey,predecessor);
  if (fingerprint !== expectedDigest)
    throw Error('Missing or mismatched macOS release evidence');
  const repo = "repos/" + repository;
  if (api(repo + "/commits/" + tag).sha !== commit) {
    throw new Error("The release tag changed after the build.");
  }
  checkPredecessor(repo,tag,bridge,predecessor);

  const releases = gh([
    "api",
    "--paginate",
    repo + "/releases?per_page=100",
    "--jq",
    ".[] | {id, tag_name, draft, prerelease}",
  ])
    .trim()
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line));
  const existing = releases.filter((release) => release.tag_name === tag);
  if (
    existing.length > 1 ||
    (existing.length === 1 && !isDraft(existing[0], tag))
  ) {
    throw new Error(
      "A published release or conflicting draft already exists for this tag.",
    );
  }
  const draft =
    existing.length === 1
      ? api(repo + "/releases/" + existing[0].id)
      : JSON.parse(
          gh([
            "api",
            "--method",
            "POST",
            repo + "/releases",
            "-f",
            "tag_name=" + tag,
            "-f",
            "target_commitish=" + commit,
            "-f",
            "name=Vesivo " + tag,
            "-F",
            "draft=true",
            "-F",
            "prerelease=false",
            "-F",
            "generate_release_notes=true",
          ]),
        );
  if (
    !isDraft(draft, tag) ||
    new Set(draft.assets.map(asset => asset.name)).size !== draft.assets.length ||
    draft.assets.some(
      (remote) => !assets.some((local) => local.name === remote.name),
    )
  ) {
    throw new Error(
      "The release draft contains unexpected assets or has already been published.",
    );
  }
  for (const remote of draft.assets) {
    if (!assets.some(local => local.name === remote.name && assetMatches(remote,local)))
      throw Error("Refusing to replace an existing draft asset.");
  }
  for (const asset of assets) {
    const remote = draft.assets.find((item) => item.name === asset.name);
    if (remote && assetMatches(remote, asset)) continue;
    const args = [
      "release",
      "upload",
      tag,
      path.join(directory, asset.name),
      "--repo",
      repository,
    ];
    if (remote) throw Error("Refusing to replace an existing draft asset.");
    gh(args);
  }

  const uploaded = api(repo + "/releases/" + draft.id);
  if (
    !isDraft(uploaded, tag) ||
    uploaded.assets.length !== assets.length ||
    !assets.every((local) =>
      uploaded.assets.some(
        (remote) => remote.name === local.name && assetMatches(remote, local),
      ),
    )
  ) {
    throw new Error(
      "GitHub release assets do not match the verified local files.",
    );
  }
  if (api(repo + "/commits/" + tag).sha !== commit) {
    throw new Error("The release tag changed before publication.");
  }
  checkPredecessor(repo,tag,bridge,predecessor);
  gh([
    "api",
    "--method",
    "PATCH",
    repo + "/releases/" + draft.id,
    "-F",
    "draft=false",
    "-f",
    "make_latest=true",
  ]);
  const tagged = api(repo + "/releases/tags/" + tag);
  const published = api(repo + "/releases/latest");
  checkPinnedRelease(repo,predecessor);
  const readChannel = (release,name) => {
    const asset = release.assets.find(a=>a.name===name);
    if (!Number.isSafeInteger(asset?.id) || asset.id <= 0 || asset.size > 65536)
      throw Error('Missing published channel asset');
    return Buffer.from(gh(['api', repo + '/releases/assets/' + asset.id, '-H', 'Accept: application/octet-stream']));
  };
  const receipt = await verifyPublishedRelease({directory,tag,commit,publicKey,bridge}, {
    tagged, latest:published, commit:api(repo + '/commits/' + tag).sha,
    taggedManifest:readChannel(tagged,currentChannel), globalManifest:readChannel(published,legacyChannel),
    ...observeTransition(repo),
  });
  assertLegacyEndpoint(bridge);
  const url = 'https://github.com/'+repository+'/releases/download/'+tag+'/'+currentChannel;
  if (!download(url,65536).equals(await checkedFile(path.join(directory,currentChannel),65536)))
    throw Error('Public release.json differs from the verified manifest');
  console.log("Published verified release " + tag);
  console.log(JSON.stringify({...receipt,sourceCommit:commit,transition:bridge.receipt,predecessor,fingerprint}));
}
export function sourceCommit(tag, cwd = process.cwd()) {
  releaseVersion(tag);
  const git = (...args) => execFileSync('git',args,{cwd, encoding:'utf8'}).trim();
  if (git('rev-parse','--is-shallow-repository')!=='false') throw Error('Full history required');
  const sha = git('rev-parse','--verify','refs/tags/'+tag+'^{commit}');
  git('merge-base','--is-ancestor',sha,'refs/remotes/origin/main');
  const stable = git('tag','--points-at',sha).split('\n').filter(t => {
    try { releaseVersion(t); return true; } catch { return false; }
  });
  if (stable.length !== 1 || stable[0]!==tag) throw Error('Expected a unique stable version at release commit');
  return sha;
}

// Freeze the published installer once, before any signing inputs are available.
// Manual replays of an already published tag use its nearest earlier release.
function publishedPredecessor(tag, manual) {
  const repo = 'repos/'+repository;
  let release = api(repo+'/releases/latest');
  if (manual && !olderVersion(release.tag_name,tag)) {
    const tags = gh(['api','--paginate',repo+'/releases?per_page=100','--jq',
      '.[] | select(.draft == false and .prerelease == false) | .tag_name']).trim().split('\n');
    const earlier = tags.filter(t=>t.startsWith('v') && versionPattern.test(t.slice(1)) && olderVersion(t,tag));
    if (!earlier.length) throw Error('Missing earlier stable release');
    const latest = earlier.reduce((a,b)=>olderVersion(a,b)?b:a);
    release = api(repo+'/releases/tags/'+latest);
  }
  const prior = release.tag_name;
  const assets = release.assets.map(a=>({name:a.name,bytes:a.size,sha256:a.digest?.slice(7)}))
    .sort((a,b)=>a.name<b.name?-1:a.name>b.name?1:0);
  if (!matchesPublished(release,prior,assets)) throw Error('Expected an intact published release');
  const receipt = {tag:prior,sourceCommit:sourceCommit(prior),assets};
  if (checkPinnedRelease(repo,receipt).id!==release.id) throw Error('Published release changed');
  return receipt;
}

export function validatePredecessor(tag, receipt) {
  assertReleaseChannel(tag);
  const prior = receipt.tag;
  checkedCommit(receipt.sourceCommit);
  if (olderVersion(prior,firstV5.tag) || !olderVersion(prior,tag))
    throw Error('Expected a stable v5 predecessor older than the target');
  const files = releaseNames(releaseVersion(prior));
  const names = [...Object.values(files),legacyChannel,currentChannel].sort();
  if (!Array.isArray(receipt.assets) || receipt.assets.length!==names.length ||
      receipt.assets.some(({name,bytes,sha256},i)=>name!==names[i] ||
        !Number.isSafeInteger(bytes) || bytes<1 || bytes>512*1024*1024 || !/^[a-f0-9]{64}$/.test(sha256)))
    throw Error('Invalid predecessor asset set');
  if (prior===firstV5.tag && !isDeepStrictEqual(receipt,firstV5))
    throw Error('The first v5 release differs from its frozen receipt');
  return receipt;
}

if (process.argv[1] && pathToFileURL(path.resolve(process.argv[1])).href === import.meta.url) {
  const [command,tag,dir] = process.argv.slice(2);
  const env = process.env;
  if (env.GITHUB_ACTIONS !== 'true' || env.GITHUB_REPOSITORY !== repository)
    throw Error('Unexpected release repository');
  assertReleaseChannel(tag);
  const commit = sourceCommit(tag);
  if (sourceCommit(transitionTag)!==frozenTransition.sourceCommit)
    throw Error('The v1.1.0 tag no longer matches its frozen receipt');
  if (sourceCommit(firstV5.tag)!==firstV5.sourceCommit)
    throw Error('The first v5 tag no longer matches its frozen receipt');
  if (env.GITHUB_EVENT_NAME==='push') {
    if (env.GITHUB_REF !== 'refs/tags/'+tag || env.GITHUB_SHA!==commit) throw Error('Tag no longer matches push');
  } else if (env.GITHUB_EVENT_NAME !== 'workflow_dispatch' || env.GITHUB_REF!=='refs/heads/main') {
    throw Error('Manual verification must run from main');
  }
  const predecessor = validatePredecessor(tag,command==='source'
    ? publishedPredecessor(tag,env.GITHUB_EVENT_NAME==='workflow_dispatch')
    : JSON.parse(env.VESIVO_PREDECESSOR));
  if (sourceCommit(predecessor.tag)!==predecessor.sourceCommit)
    throw Error('The predecessor tag no longer matches the release source');
  const chain = [frozenTransition.sourceCommit,firstV5.sourceCommit,predecessor.sourceCommit,commit];
  for (let i=1;i<chain.length;i++)
    execFileSync('git',['merge-base','--is-ancestor',chain[i-1],chain[i]]);
  if (command==='source') {
    const output = 'commit='+commit+'\ntag='+tag+'\npredecessor='+JSON.stringify(predecessor)+'\n';
    await writeFile(env.GITHUB_OUTPUT, output, {flag:'a'});
  } else if (command==='transition') {
    await fetchTransition(env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY,predecessor);
  } else if (command==='checked') {
    const checked = await checkedRelease(dir,tag,commit,env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY,predecessor);
    if (checked.fingerprint !== env.VESIVO_SIGNED_DIGEST)
      throw Error('Missing signing evidence or release files changed during native verification');
    await writeFile(env.GITHUB_OUTPUT,'digest='+checked.fingerprint+'\n',{flag:'a'});
  } else if (command==='publish' && env.GITHUB_EVENT_NAME==='push' && commit===env.VESIVO_RELEASE_COMMIT) {
    await publishRelease(dir,tag,commit,env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY,env.VESIVO_RELEASE_DIGEST,predecessor);
  } else throw Error('Publishing requires a verified stable tag push');
}
