//! Windows children must be inside the job from the first instruction. A
//! post-spawn assignment leaves an escape window on early parent exit. Only
//! the three child pipe ends are in the inheritance list, never the job.
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io,
    mem::{size_of, size_of_val},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        JobObjects::*,
        Pipes::CreatePipe,
        SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW},
        Threading::*,
    },
};
use zeroize::Zeroizing;

fn invalid() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}
fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn directory(read: unsafe extern "system" fn(*mut u16, u32) -> u32) -> io::Result<PathBuf> {
    let mut buf = [0; 32768];
    let n = unsafe { read(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(OsString::from_wide(&buf[..n]).into())
}
pub fn system_dir() -> io::Result<PathBuf> {
    directory(GetSystemDirectoryW)
}
pub fn environment(command: &mut Command) -> io::Result<()> {
    let windows = directory(GetWindowsDirectoryW)?;
    command
        .env_clear()
        .env("SystemRoot", &windows)
        .env("WINDIR", &windows)
        .env("PATH", system_dir()?);
    Ok(())
}
fn wide(s: &OsStr) -> io::Result<Vec<u16>> {
    let mut value: Vec<_> = s.encode_wide().collect();
    if value.contains(&0) {
        return Err(invalid());
    }
    value.push(0);
    Ok(value)
}

// Force quotes even for empty arguments. No cmd.exe, PATHEXT or batch files.
fn command_line(cmd: &Command) -> io::Result<Zeroizing<Vec<u16>>> {
    let mut line = Zeroizing::new(Vec::new());
    for value in std::iter::once(cmd.get_program()).chain(cmd.get_args()) {
        if !line.is_empty() {
            line.push(32);
        }
        line.push(34);
        let mut slashes = 0;
        for ch in value.encode_wide() {
            match ch {
                0 => return Err(invalid()),
                92 => {
                    slashes += 1;
                    continue;
                }
                34 => {
                    slashes = 2 * slashes + 1;
                }
                _ => (),
            }
            line.extend(std::iter::repeat_n(92, slashes));
            slashes = 0;
            line.push(ch);
        }
        line.extend(std::iter::repeat_n(92, slashes * 2));
        line.push(34);
    }
    line.push(0);
    if line.len() > 32767 {
        return Err(invalid());
    }
    Ok(line)
}

fn environment_block(cmd: &Command) -> io::Result<Zeroizing<Vec<u16>>> {
    // Intentionally serialize only the explicitly specified entries. Names
    // are our own ASCII constants; values (including home) may be Unicode.
    let mut vars = std::collections::BTreeMap::new();
    for (key, value) in cmd.get_envs() {
        let Some(value) = value else { continue };
        let key = key.to_str().ok_or_else(invalid)?;
        if key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || vars.insert(key.to_ascii_uppercase(), value).is_some()
        {
            return Err(invalid());
        }
    }
    if !vars.contains_key("SYSTEMROOT") {
        return Err(invalid());
    }
    let mut block = Zeroizing::new(Vec::new());
    for (k, v) in vars {
        block.extend(k.encode_utf16());
        block.push(61);
        if v.encode_wide().any(|ch| ch == 0) {
            return Err(invalid());
        }
        block.extend(v.encode_wide());
        block.push(0);
    }
    block.push(0);
    Ok(block)
}
fn pipe(input: bool) -> io::Result<(File, File)> {
    let (mut read, mut write) = (null_mut(), null_mut());
    unsafe {
        check(CreatePipe(&mut read, &mut write, null(), 0))?;
        let pair = (File::from_raw_handle(read), File::from_raw_handle(write));
        let (parent, child) = if input { (pair.1, pair.0) } else { pair };
        check(SetHandleInformation(
            child.as_raw_handle(),
            HANDLE_FLAG_INHERIT,
            HANDLE_FLAG_INHERIT,
        ))?;
        Ok((parent, child))
    }
}

struct Attributes(Vec<usize>);
impl Attributes {
    fn ptr(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_ptr().cast_mut().cast()
    }
    fn new() -> io::Result<Self> {
        let mut bytes = 0;
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut bytes);
            if bytes == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut entries = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            check(InitializeProcThreadAttributeList(
                entries.as_mut_ptr().cast(),
                2,
                0,
                &mut bytes,
            ))?;
            Ok(Self(entries))
        }
    }
    // Keep both slices alive until after CreateProcessW and list deletion.
    unsafe fn list(&mut self, key: u32, values: &[HANDLE]) -> io::Result<()> {
        check(unsafe {
            UpdateProcThreadAttribute(
                self.ptr(),
                0,
                key as usize,
                values.as_ptr().cast(),
                size_of_val(values),
                null_mut(),
                null(),
            )
        })
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.ptr());
        }
    }
}

pub struct JobChild {
    job: OwnedHandle,
    process: OwnedHandle,
    pid: u32,
    pub stdin: Option<File>,
    pub stdout: Option<File>,
    pub stderr: Option<File>,
}
impl JobChild {
    /// The CLI and worker use a single-process job. Only helpers which
    /// actually need descendants may request a larger, still bounded job.
    pub fn spawn(cmd: &Command, limit: u32) -> io::Result<Self> {
        let path = Path::new(cmd.get_program());
        let cwd = cmd
            .get_current_dir()
            .filter(|p| p.is_absolute())
            .ok_or_else(invalid)?;
        if limit == 0
            || !path.is_absolute()
            || !path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
        {
            return Err(invalid());
        }
        let exe = wide(cmd.get_program())?;
        let cwd = wide(cwd.as_os_str())?;
        let mut line = command_line(cmd)?;
        let env = environment_block(cmd)?;
        unsafe {
            let raw = CreateJobObjectW(null(), null());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(raw);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
            limits.BasicLimitInformation.ActiveProcessLimit = limit;
            check(SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            ))?;

            let (stdin, input) = pipe(true)?;
            let (stdout, output) = pipe(false)?;
            let (stderr, error) = pipe(false)?;
            let handles = [
                input.as_raw_handle(),
                output.as_raw_handle(),
                error.as_raw_handle(),
            ];
            let jobs = [raw];
            let mut attrs = Attributes::new()?;
            attrs.list(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles)?;
            attrs.list(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
            let mut info = STARTUPINFOEXW::default();
            info.StartupInfo.cb = size_of_val(&info) as u32;
            info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            info.StartupInfo.hStdInput = handles[0];
            info.StartupInfo.hStdOutput = handles[1];
            info.StartupInfo.hStdError = handles[2];
            info.lpAttributeList = attrs.ptr();
            let mut process = PROCESS_INFORMATION::default();
            check(CreateProcessW(
                exe.as_ptr(),
                line.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT,
                env.as_ptr().cast(),
                cwd.as_ptr(),
                &info.StartupInfo,
                &mut process,
            ))?;
            drop(OwnedHandle::from_raw_handle(process.hThread));
            Ok(Self {
                job,
                process: OwnedHandle::from_raw_handle(process.hProcess),
                pid: process.dwProcessId,
                stdin: Some(stdin),
                stdout: Some(stdout),
                stderr: Some(stderr),
            })
        }
    }
    pub fn id(&self) -> u32 {
        self.pid
    }
    pub fn kill(&self) -> io::Result<()> {
        check(unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) })
    }
    pub fn empty(&self) -> io::Result<bool> {
        let mut stats = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        check(unsafe {
            QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut stats).cast(),
                size_of_val(&stats) as u32,
                null_mut(),
            )
        })?;
        Ok(stats.ActiveProcesses == 0)
    }
    pub fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
        self.status(0)
    }
    /// Observe the original process handle for a bounded shutdown interval.
    /// The caller owns and closes any pipe it has already taken from us.
    pub fn wait_timeout(&self, timeout: std::time::Duration) -> io::Result<Option<ExitStatus>> {
        self.status(timeout.as_millis().min(u128::from(INFINITE - 1)) as u32)
    }
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        drop(self.stdin.take());
        self.status(INFINITE)?
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }
    fn status(&self, ms: u32) -> io::Result<Option<ExitStatus>> {
        unsafe {
            let raw = self.process.as_raw_handle();
            match WaitForSingleObject(raw, ms) {
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    check(GetExitCodeProcess(raw, &mut code))?;
                    Ok(Some(ExitStatus::from_raw(code)))
                }
                WAIT_TIMEOUT => Ok(None),
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
}
