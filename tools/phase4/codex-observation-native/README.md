# Codex startup observation producer (preparation only)

This standalone tool reproduces the production one-shot startup-config command.
It is not the signed Vesivo client, a login flow, or Codex acceptance. The current
change only compiles the tool and runs the two original pure preparation targets
plus one new bounded-metadata aggregate. No producer,
installed SDK, policy probe, system log query, account, or network request was run.
The new proposal is `docs/phase4/native/codex-current-startup-observation-plan.md`,
SHA-256 `46ddb89b3410e185024ba841fcc1f24cdbdc2d102fa95298324831909e32398b`.
It needs its own new approval. The old closed BASE, `a001` executable and original
failure records remain historical and must not be overwritten or replayed.

## Exact production inputs

`source-pins.json` pins nine project files. `build.rs` verifies their SHA-256,
then extracts 17 unmodified source blocks from `codex.rs`: the supported path and
version, profile overrides, startup argv transformation, file-only binary hash,
and fixed error classifier/guards. The generated block digests are in Cargo's
`OUT_DIR/extracted-blocks.json`. Package version 1.0.0 equals the pinned product
version, including the startup client-info argument.

The normal library dependency directly includes production `codex_owned`,
`codex_policy` (through owned), `codex_sandbox`, `codex_installation` and
`external_runtime` modules. Thin wrappers expose their existing decisions; no
sandbox rule or policy check is copied or weakened. A static-error adapter replaces
the unrelated product IPC error carrier. Library tests/doctests are disabled;
only the three named binary tests are preparation targets; rechecks do not add
unique targets to the earlier preparation count.

The independent parent constructs the same `sandbox-exec -p <production profile>
<fixed executable> <production startup argv>`, `env_clear`, owned environment,
`PATH=/usr/bin:/bin`, log/remote-control flags, child umask 022 and `setpgid(0,0)`.
Only paths are relocated into a fresh project-owned private directory. An empty
MCP set and `model=None` correspond to production's initial empty-profile bootstrap.
The built-in instruction file and empty OpenSSL config are the production inputs.
`--stdio` is replaced by `--print-startup-config` and `--startup-client-info` by the
actual production transformation. No stdio RPC, login, thread, tool or model is sent.

## Future approval and remaining prerequisite

No approved binding or owner record is supplied by this change. The entry accepts
only `<this worktree>/.local/codex-current-startup-observation/approved-startup-binding.json`.
It requires an exact, private 0600 owner record at `owner-approval.json`, its byte
hash, this producer's byte hash, the above plan hash and the **previously bound**
SDK SHA-256. Both owner record and binding must carry the fixed expected hash
`e1c3d034b7fd295d160d6ab412357f9c54241c8ed7a2a861f4730b8a4dd88ddb`.
Unknown fields and unbound values are rejected before any installed SDK/policy
access or run creation. The owner record must explicitly approve file-only
detection 1, SDK process 1 / at most 30 seconds, production machine-policy metadata
and forced-preference booleans; preference values, SDK `--version`, login, OAuth
and models must remain false. SDK-internal networking is not instrumented.

The exact structs in `src/main.rs` are the binding schema. In particular, the
owner record's `maximumSdkProcesses=1`, `maximumDurationMs=30000`,
`machinePolicyMetadata=true`, `parentHomeForManagementMetadataOnly=true`,
`forcedPreferenceBooleans=true` and
`preferenceValues=false` are mandatory. `sdkVersionProcess`, `login`, `oauth` and
`models` are false; `networkActivityNotFullyInstrumentedAcknowledged` is true.
`runName` is fixed `run-01` and cannot be replayed or overwritten.

**Root's separate read-only identity result supplies the new expected hash** and
size 298,503,808 bytes. It is not proof of a running version or a build from official
`ad9d659a8491fc5169a00dcf7b7e6ca8a87adf69`. A has not reread the installed SDK.
The old `3b6` expectation and its original evidence remain history. Future approved
detection compares the new fixed expectation exactly, never self-fills it, and
stops on change. The digest computed by that same single production hash read is
saved as `observedSdkSha256` for both matching and mismatching outcomes, or null if
no valid digest was obtained. It is not a stable-fd identity check and is labelled
`stableFdIdentityEstablished=false`. No extra code read or `--version` is added.

The same already bounded JSON stdout can supply `runtimeVersionReport`, limited
to `0.171.0-alpha.13`, `0.171.0-alpha.13.2`, `not_observed` (missing field) or
`unrecognized` (every other value/shape). No unknown string, raw output or digest
of provider text is saved. `reportOnly=true` and `productionVersionUnchanged=true`
are explicit: production `VERSION` and its validator remain exactly 13. Reporting
13.2 never accepts compatibility, ignores errors/managed requirements or creates
product ready proof.

Before bootstrap, the **production** `PolicyGuard::native().check()` must succeed:
fixed `/etc` roots/file metadata and two `CFPreferencesAppValueIsForced` booleans.
No preference values, host config contents or authentication are read/copied by
the producer. The parent guard is not SDK `AppSynchronize` and does not replace it.
If these metadata/boolean reads are not explicitly allowed, equivalent startup
cannot proceed. A five-second observation limit never treats an unavailable or
late policy result as absence; no SDK can spawn after that failure.

## Saved output and limits

After new approval, a new 0700 `.local/codex-current-startup-observation/run-01`
directory is created without recursive mkdir.
An exclusive reservation is saved before file detection/policy/spawn. Only the SDK
may create `installation_id`; no installation or auth file is fabricated/copied.
If present after confirmed exit, the original installation guard verifies it and
only a boolean is emitted.

`startup-spawn.json` records the direct child PID, native-parent PID, observed group
and UTC start. `producer-result.json` adds UTC end, monotonic elapsed time, fixed
error class, actual exit/cleanup outcomes and profile/argv/source provenance.
`binding` is null unless the actual group and exit/convergence are confirmed and
both UTC and monotonic windows are at most 30 seconds. Otherwise it is exactly:

`{schemaVersion, origin, pid, parentPid, processGroup, startedAt, endedAt}`.

The same closed object is also saved as `execution-binding.json` for the separate
event parser. UTC uses fixed millisecond RFC3339 `Z`; no SDK text supplies time/PID.
The startup read phase stops by 26 seconds, leaving up to four seconds for TERM,
then KILL of only the owned child group and reap/group-empty observation. Failure
or uncertainty remains failure. Blocking OS/file calls are not a real-time wall
clock guarantee; an unconfirmed/overlong run does not get an executable event
binding. Receipt success means the diagnostic result was saved, not SDK success.
`termAttemptCompleted` and `killAttemptCompleted` report a signal attempt returning
Ok (including an already absent group/ESRCH), not confirmed signal delivery.
PID ownership identifies the directly spawned sandbox-exec child; a spawn alone
does not independently prove that the SDK image executed.

Stdout is bounded to 1 MiB in memory and parsed as one JSON document. Stderr is
bounded and discarded. Neither raw stream, provider message/detail, arbitrary
path, identity, auth value, or unknown service name is persisted. Only the existing
fixed startup classes are emitted. No model/login request is sent by this tool;
SDK internal network activity and platform denial causes are not established.

Offline preparation uses the existing pinned Rust 1.97.1 / CLT / project cache:
`cargo test --locked --offline --bin vesivo-codex-startup-observation
observation_preparation_tests::preparation_`. This is a test command, **not** a
producer startup command. Actual startup remains unapproved and must not be run
from this README.
All preparation builds/tests use `env -i`, project-owned HOME/TMPDIR/CARGO_HOME
and a new `.local/codex-current-observation-build` target, preserving old binaries.
Root must separately build its execution copy so its project root is baked in.
