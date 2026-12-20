#!/bin/bash
# Run the shipped v1.0.0 verifier unchanged against the signed transition.
set -euo pipefail
umask 077
test "$VESIVO_RELEASE_TAG" = v1.1.0
original=15aeb373d7bb4ab39020ae0725fcdb89425a4500
test "$(git rev-parse 'refs/tags/v1.0.0^{commit}')" = "$original"

# The new updater consumes these files again for the rollback and retry test.
previous="$PWD/.local/previous-release"
mkdir "$previous"
(
  cd "$previous"
  for name in latest.json Vesivo-v1.0.0-macos-arm64.app.tar.gz; do
    curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
      --retry 3 --max-time 240 --output "$name" \
      "https://github.com/Orivelle-Labs/Vesivo/releases/download/v1.0.0/$name"
  done
  shasum -a 256 --check <<'HASHES'
0fbdf7fdda0ce4223fe28e99fd8d814ff47ff299a9206289447b7ba1a4a78834  latest.json
ef73cdab80b0c9792099f03b258a852385d17cb09c989b7ffbaed3593a16a0db  Vesivo-v1.0.0-macos-arm64.app.tar.gz
HASHES
)

legacy="$PWD/.local/original-verifier"
mkdir "$legacy"
git archive "$original" src-tauri config test/github/updater-wire.json | tar -xf - -C "$legacy"
# Keep Cargo from discovering the enclosing 1.1 workspace.
printf '[workspace]\nmembers = ["src-tauri"]\nresolver = "2"\n' > "$legacy/Cargo.toml"
cp "$legacy/src-tauri/Cargo.lock" "$legacy/Cargo.lock"
cp -R src-tauri/resources "$legacy/src-tauri/resources"
mkdir "$legacy/.local"
cp -R .local/github-release "$legacy/.local/github-release"
cargo test --offline --locked --manifest-path "$legacy/src-tauri/Cargo.toml" --lib \
  updates::install::tests::release_archive -- --ignored --exact --nocapture | tee "$legacy/verification.log"
grep -q 'test result: ok. 1 passed' "$legacy/verification.log"
