#!/bin/bash
# Build each historical installer's unmodified test entry point from its tag.
# Both upgrade paths have to pass before the v5 asset set can leave this job.
set -euo pipefail
umask 077
test "$VESIVO_RELEASE_TAG" = v1.2.0
original=15aeb373d7bb4ab39020ae0725fcdb89425a4500
bridge=a96ba426822f7ba575210b92d5b2ab796bcb4494
test "$(git rev-parse 'refs/tags/v1.0.0^{commit}')" = "$original"
test "$(git rev-parse 'refs/tags/v1.1.0^{commit}')" = "$bridge"
prior="$PWD/.local/original-release"
previous="$PWD/.local/previous-release"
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
  import {verifiedTransition} from "./tools/github/release.mjs";
  await verifiedTransition(".local/previous-release", process.env.VESIVO_RELEASE_UPDATER_PUBLIC_KEY);
'

legacy="$PWD/.local/original-verifier"
transition="$PWD/.local/transition-verifier"
mkdir "$legacy" "$transition"
git archive "$original" src-tauri config test/github/updater-wire.json | tar -xf - -C "$legacy"
printf '[workspace]\nmembers = ["src-tauri"]\nresolver = "2"\n' > "$legacy/Cargo.toml"
cp "$legacy/src-tauri/Cargo.lock" "$legacy/Cargo.lock"
git archive "$bridge" src-tauri config crates Cargo.toml Cargo.lock test/github/updater-wire.json | tar -xf - -C "$transition"

verify_pair() {
  local src="$1" from="$2" to="$3" tag="$4"
  # Both verifier test targets include the development resource manifest at
  # compile time. Only the independently signed archives below are installed.
  cp -R .local/test-v4 "$src/src-tauri/resources"
  mkdir "$src/.local"
  cp -R "$from" "$src/.local/previous-release"
  cp -R "$to" "$src/.local/github-release"
  VESIVO_RELEASE_TAG="$tag" VESIVO_TEST_UPGRADE_PAIR=1 \
    cargo test --offline --locked --manifest-path "$src/src-tauri/Cargo.toml" --lib \
      updates::install::tests::release_archive -- --ignored --exact --nocapture | tee "$src/verification.log"
  grep -q 'test result: ok. 1 passed' "$src/verification.log"
  grep -q 'Verified signed bundle swap, interrupted activation, rollback and retry' "$src/verification.log"
}
verify_pair "$legacy" "$prior" "$previous" v1.1.0
cmp "$previous/latest.json" "$current/latest.json"
verify_pair "$transition" "$previous" "$current" v1.2.0
