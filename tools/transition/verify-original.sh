#!/bin/bash
# Build each historical installer's unmodified test entry point from its tag.
# All supported upgrade paths must pass before publication.
set -euo pipefail
umask 077
original=15aeb373d7bb4ab39020ae0725fcdb89425a4500
bridge=a96ba426822f7ba575210b92d5b2ab796bcb4494
v5=$(node --input-type=module -e '
  import assert from "node:assert/strict";
  import {validatePredecessor} from "./tools/github/release.mjs";
  const env = process.env;
  const prior = validatePredecessor(env.VESIVO_RELEASE_TAG, JSON.parse(env.VESIVO_PREDECESSOR));
  assert.equal(prior.tag, env.VESIVO_PREVIOUS_TAG);
  console.log(prior.sourceCommit);
')
test "$(git rev-parse 'refs/tags/v1.0.0^{commit}')" = "$original"
test "$(git rev-parse 'refs/tags/v1.1.0^{commit}')" = "$bridge"
test "$(git rev-parse "refs/tags/$VESIVO_PREVIOUS_TAG^{commit}")" = "$v5"
git merge-base --is-ancestor "$v5" HEAD
prior="$PWD/.local/original-release"
previous="$PWD/.local/transition-release"
stable="$PWD/.local/previous-release"
current="$PWD/.local/github-release"

# A local rehearsal can supply these two exact public files offline.
if [[ ! -d "$prior" ]]; then
  mkdir "$prior"
  for name in latest.json Vesivo-v1.0.0-macos-arm64.app.tar.gz; do
    curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
      --retry 3 --max-time 240 --output "$prior/$name" \
      "https://github.com/Orivelle-Labs/Vesivo/releases/download/v1.0.0/$name"
  done
fi
(
  cd "$prior"
  shasum -a 256 --check <<'HASHES'
0fbdf7fdda0ce4223fe28e99fd8d814ff47ff299a9206289447b7ba1a4a78834  latest.json
ef73cdab80b0c9792099f03b258a852385d17cb09c989b7ffbaed3593a16a0db  Vesivo-v1.0.0-macos-arm64.app.tar.gz
HASHES
)
node --input-type=module -e '
  import {verifiedPredecessor, verifiedTransition} from "./tools/github/release.mjs";
  const key = process.env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY;
  const bridge = await verifiedTransition(".local/transition-release", key);
  await verifiedPredecessor(".local/previous-release", key, bridge, JSON.parse(process.env.VESIVO_PREDECESSOR));
'

legacy="$PWD/.local/original-verifier"
transition="$PWD/.local/transition-verifier"
predecessor="$PWD/.local/v5-verifier"
mkdir "$legacy" "$transition" "$predecessor"
git archive "$original" src-tauri config test/github/updater-wire.json | tar -xf - -C "$legacy"
printf '[workspace]\nmembers = ["src-tauri"]\nresolver = "2"\n' > "$legacy/Cargo.toml"
cp "$legacy/src-tauri/Cargo.lock" "$legacy/Cargo.lock"
git archive "$bridge" src-tauri config crates Cargo.toml Cargo.lock test/github/updater-wire.json | tar -xf - -C "$transition"
# The previous stable version changes every release. Its Rust code can embed
# files from outside the workspace, including the login page's SVGs in 1.2.4.
git archive "$v5" | tar -xf - -C "$predecessor"

verify_pair() {
  local src="$1" from="$2" to="$3" tag="$4"
  # The verifier test targets include the development resource manifest at
  # compile time. Only the independently signed archives below are installed.
  cp -R "$5" "$src/src-tauri/resources"
  mkdir "$src/.local"
  cp -R "$from" "$src/.local/previous-release"
  cp -R "$to" "$src/.local/github-release"
  # Archived workspaces reuse the same package names and 0.0.0 versions.
  # Isolate their path dependencies and keep each single-use build small.
  CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 \
  VESIVO_RELEASE_TAG="$tag" VESIVO_TEST_UPGRADE_PAIR=1 \
    cargo test --offline --locked --target-dir "$src/.local/target" \
      --manifest-path "$src/src-tauri/Cargo.toml" --lib \
      updates::install::tests::release_archive -- --ignored --exact --nocapture | tee "$src/verification.log"
  grep -q 'test result: ok. 1 passed' "$src/verification.log"
  grep -q 'Verified signed bundle swap, interrupted activation, rollback and retry' "$src/verification.log"
}
verify_pair "$legacy" "$prior" "$previous" v1.1.0 .local/test-v4
cmp "$previous/latest.json" "$current/latest.json"
verify_pair "$transition" "$previous" "$current" "$VESIVO_RELEASE_TAG" .local/test-v4
verify_pair "$predecessor" "$stable" "$current" "$VESIVO_RELEASE_TAG" src-tauri/resources
