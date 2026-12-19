import { execFileSync } from "node:child_process";
import { createHash, createPublicKey, verify } from "node:crypto";
import { createReadStream } from "node:fs";
import { lstat, readFile, readdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { pathToFileURL } from "node:url";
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
  if (!stat.isFile() || !stat.size) throw Error('Expected a nonempty release file');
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

export async function assembleRelease(directory, tag, publicKey) {
  const version = releaseVersion(tag);
  const files = releaseNames(version);
  const required = Object.values(files);
  const permitted = new Set([...required,'latest.json']);
  const entries = await readdir(directory);
  if (entries.some(file=>!permitted.has(file)) || required.some(file=>!entries.includes(file)))
    throw Error('Missing or unexpected release file');
  const sigPath = path.join(directory, files.signature);
  const info = await lstat(sigPath);
  if (!info.isFile() || info.size > 16384) throw Error('Invalid signature file');
  const signature = (await readFile(sigPath,'utf8')).trim();
  await verifyUpdaterSignature(path.join(directory, files.update), signature, version, publicKey);
  const url = 'https://github.com/' + repository + '/releases/download/' + tag + '/' + files.update;
  const manifest = {version, platforms: {'darwin-aarch64': {url,signature}}};
  const manifestPath = path.join(directory,'latest.json');
  const data = JSON.stringify(manifest,null,2)+'\n';
  if (entries.includes('latest.json')) {
    if (!(await lstat(manifestPath)).isFile() || await readFile(manifestPath,'utf8') !== data)
      throw Error('Manifest differs from the verified release');
  } else await writeFile(manifestPath, data, {flag:'wx'});
  return Promise.all([...permitted].sort().map(async name => ({name,...await digest(path.join(directory,name))})));
}

function gh(args) {
  return execFileSync("gh", args, {
    encoding: "utf8",
    timeout: 180_000,
    maxBuffer: 4 * 1024 * 1024,
  });
}

function api(endpoint, optional = false) {
  try {
    return JSON.parse(gh(["api", endpoint]));
  } catch (error) {
    if (optional && /HTTP 404\b/.test(String(error.stderr))) return undefined;
    throw error;
  }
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

async function publishRelease(directory, tag, repository, commit, publicKey) {
  const assets = await assembleRelease(directory, tag, publicKey);
  const repo = "repos/" + repository;
  if (api(repo + "/commits/" + tag).sha !== commit) {
    throw new Error("The release tag changed after the build.");
  }
  const latest = api(repo + "/releases/latest", true);
  if (latest && !olderVersion(latest.tag_name, tag)) {
    throw new Error(
      "The release tag must be newer than the current stable release.",
    );
  }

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
    draft.assets.some(
      (remote) => !assets.some((local) => local.name === remote.name),
    )
  ) {
    throw new Error(
      "The release draft contains unexpected assets or has already been published.",
    );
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
  console.log("Published verified release " + tag);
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

if (process.argv[1] && pathToFileURL(path.resolve(process.argv[1])).href === import.meta.url) {
  const [command,tag,dir] = process.argv.slice(2);
  const env = process.env;
  if (env.GITHUB_ACTIONS !== 'true' || env.GITHUB_REPOSITORY !== repository)
    throw Error('Unexpected release repository');
  const commit = sourceCommit(tag);
  if (env.GITHUB_EVENT_NAME==='push') {
    if (env.GITHUB_REF !== 'refs/tags/'+tag || env.GITHUB_SHA!==commit) throw Error('Tag no longer matches push');
  } else if (env.GITHUB_EVENT_NAME !== 'workflow_dispatch' || env.GITHUB_REF!=='refs/heads/main') {
    throw Error('Manual verification must run from main');
  }
  if (command==='source') {
    await writeFile(env.GITHUB_OUTPUT, 'commit='+commit+'\ntag='+tag+'\n', {flag:'a'});
  } else if (command==='publish' && env.GITHUB_EVENT_NAME==='push' && commit===env.VESIVO_RELEASE_COMMIT) {
    await publishRelease(dir,tag,repository,commit,env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY);
  } else throw Error('Publishing requires a verified stable tag push');
}
