//! Exercise the real process runner, argv, JSON parser and scratch lifecycle.
//! Only fixed test programs are started. No account, network or CLI is needed.
use super::*;

#[cfg(unix)]
const SCRIPT: &str = r#"set -eu
IFS='|'
[ "$*" = "$VESIVO_EXPECTED_ARGS" ]
/bin/cp "$VESIVO_DATA_DIR/source.bin" original.bin
if [ -n "${VESIVO_WAIT:-}" ]; then exec /bin/sleep 10; fi
printf '%s' "$VESIVO_RECEIPT"
"#;

#[cfg(windows)]
const SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
# Inspect the native argv before PowerShell's parameter binder can reinterpret flags.
$argv = [Environment]::GetCommandLineArgs()
$first = [Array]::IndexOf($argv, '-File') + 2
if ($first -lt 2 -or ($argv[$first..($argv.Length-1)] -join '|') -cne $env:VESIVO_EXPECTED_ARGS) { exit 23 }
$source = [IO.Path]::Combine($env:VESIVO_DATA_DIR, 'source.bin')
$file = [IO.Path]::Combine([Environment]::CurrentDirectory, 'original.bin')
[IO.File]::WriteAllBytes($file, [IO.File]::ReadAllBytes($source))
if ($env:VESIVO_EXTRA_SIZE) {
    $extra = [IO.File]::Create($file + '.partial')
    try { $extra.SetLength([long]$env:VESIVO_EXTRA_SIZE) } finally { $extra.Dispose() }
}
if ($env:VESIVO_WAIT) { [Threading.Thread]::Sleep(10000) }
[Console]::Out.Write($env:VESIVO_RECEIPT)
"#;

pub(super) struct Fixture {
    root: Scratch,
    base: PathBuf,
    script: PathBuf,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let root = Scratch::create(&std::env::temp_dir()).unwrap();
        let base = vesivo_core::feishu_directory(&root.0, None);
        for dir in [
            "cwd", "tmp", "home", "cache", "config", "logs", "data", "state",
        ] {
            platform::create_private_dir_all(base.join(dir)).unwrap();
        }
        let script = root.0.join(if cfg!(windows) {
            "fixture cli.ps1"
        } else {
            "fixture cli.sh"
        });
        fs::write(&script, SCRIPT).unwrap();
        Self { root, base, script }
    }

    pub(super) fn command(&self, args: &str, bytes: &[u8], receipt: V) -> Command {
        fs::write(self.root.0.join("source.bin"), bytes).unwrap();
        #[cfg(unix)]
        let program = PathBuf::from("/bin/sh");
        #[cfg(windows)]
        let program = vesivo_core::windows_job::system_dir()
            .unwrap()
            .join(r"WindowsPowerShell\v1.0\powershell.exe");
        let mut command = environment(&self.root.0, &program, &self.base);
        #[cfg(windows)]
        command.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-File"]);
        // Treat the synthetic receipt as data, never as script text. A literal
        // separator checks argv boundaries as well as the order of flags.
        command
            .arg(&self.script)
            .env("VESIVO_EXPECTED_ARGS", args.replace(' ', "|"))
            .env("VESIVO_RECEIPT", receipt.to_string());
        command
    }

    pub(super) fn clean(&self) -> bool {
        fs::read_dir(self.base.join("cwd"))
            .unwrap()
            .next()
            .is_none()
    }

    pub(super) fn has_output(&self) -> bool {
        fs::read_dir(self.base.join("cwd"))
            .unwrap()
            .any(|entry| entry.unwrap().path().join(FILE).is_file())
    }
}
