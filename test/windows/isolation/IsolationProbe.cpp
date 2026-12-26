// P0 only. The caller creates a disposable local account with an empty profile.
// No live login, arbitrary commands, host credentials or network capabilities.
#define _WIN32_WINNT 0x0A00
#define NOMINMAX
#include <windows.h>
#include <userenv.h>
#include <sddl.h>
#include <shlobj.h>
#include <filesystem>
#include <fstream>
#include <map>
#include <memory>
#include <string>
#include <vector>
#pragma comment(lib, "userenv.lib")
#pragma comment(lib, "advapi32.lib")
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "shell32.lib")

namespace fs = std::filesystem;
using std::wstring;

struct Error { const char* step; DWORD code; };

void check(bool ok, const char* step) {
    if (!ok) throw Error{step, GetLastError()};
}

void verify(HRESULT hr, const char* step) {
    if (FAILED(hr)) throw Error{step, static_cast<DWORD>(hr)};
}

using Handle = std::unique_ptr<void, decltype(&CloseHandle)>;
Handle handle(HANDLE h, const char* step) {
    check(h && h != INVALID_HANDLE_VALUE, step);
    return Handle(h, CloseHandle);
}

struct Profile {
    wstring name = L"Vesivo.P0." + std::to_wstring(GetCurrentProcessId());
    PSID sid = nullptr;
    Profile() {
        verify(CreateAppContainerProfile(name.c_str(), L"Vesivo P0", L"Offline fixture",
            nullptr, 0, &sid), "create_profile");
    }
    ~Profile() {
        FreeSid(sid);
        DeleteAppContainerProfile(name.c_str());
    }
    fs::path directory() const {
        LPWSTR id = nullptr, folder = nullptr;
        check(ConvertSidToStringSidW(sid, &id), "profile_sid");
        auto hr = GetAppContainerFolderPath(id, &folder);
        LocalFree(id);
        verify(hr, "profile_folder");
        fs::path result(folder);
        CoTaskMemFree(folder);
        return result / "LocalState" / "fixture";
    }
};

bool hasHostStore() {
    HKEY key = nullptr;
    LSTATUS rc = RegOpenKeyExW(HKEY_CURRENT_USER, L"Software\\LarkCli\\keychain", 0,
                                KEY_READ, &key);
    if (rc == ERROR_FILE_NOT_FOUND || rc == ERROR_PATH_NOT_FOUND) return false;
    if (rc != ERROR_SUCCESS) throw Error{"host_registry", static_cast<DWORD>(rc)};
    RegCloseKey(key);
    return true;
}

// This helper is the only other executable besides the pinned CLI. It tests
// the actual token, an allowed write and a denied read, then awaits job close.
int boundary(const wchar_t* privateFile) {
    HANDLE h = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &h)) return 10;
    DWORD container = 0, bytes = 0;
    BOOL success = GetTokenInformation(h, TokenIsAppContainer, &container, sizeof(container), &bytes);
    CloseHandle(h);
    if (!success || container != 1) return 11;
    HANDLE outside = CreateFileW(privateFile, GENERIC_READ, FILE_SHARE_READ, nullptr,
                                  OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (outside != INVALID_HANDLE_VALUE) { CloseHandle(outside); return 12; }
    if (GetLastError() != ERROR_ACCESS_DENIED) return 13;
    std::ofstream ready("boundary.ok");
    ready << "restricted";
    ready.close();
    if (!ready) return 14;
    Sleep(60000);
    return 15;
}

wstring environment(const fs::path& dir) {
    wchar_t windows[MAX_PATH] = {};
    const UINT size = GetWindowsDirectoryW(windows, MAX_PATH);
    check(size > 0 && size < MAX_PATH, "windows_directory");
    std::map<wstring, wstring> vars = {
        {L"APPDATA", dir}, {L"HOME", dir}, {L"LOCALAPPDATA", dir},
        {L"LARKSUITE_CLI_CONFIG_DIR", dir / "config"}, {L"LARKSUITE_CLI_LOG_DIR", dir / "logs"},
        {L"LARKSUITE_CLI_NO_SKILLS_NOTIFIER", L"1"}, {L"LARKSUITE_CLI_NO_UPDATE_NOTIFIER", L"1"},
        {L"PATH", fs::path(windows) / "System32"}, {L"SYSTEMROOT", windows},
        {L"TEMP", dir}, {L"TMP", dir}, {L"USERPROFILE", dir}, {L"WINDIR", windows}
    };
    wstring block;
    for (const auto& [key, value] : vars) block += key + L"=" + value + L'\0';
    return block; // The trailing string terminator provides the second NUL.
}

struct Attributes {
    std::vector<unsigned char> buffer;
    LPPROC_THREAD_ATTRIBUTE_LIST list;
    explicit Attributes(DWORD count) {
        SIZE_T size = 0;
        InitializeProcThreadAttributeList(nullptr, count, 0, &size);
        buffer.resize(size);
        list = reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(buffer.data());
        check(InitializeProcThreadAttributeList(list, count, 0, &size), "attribute_list");
    }
    ~Attributes() { DeleteProcThreadAttributeList(list); }
    template<typename T> void add(DWORD_PTR key, T& value) {
        check(UpdateProcThreadAttribute(list, 0, key, &value, sizeof(value), nullptr, nullptr), "attribute");
    }
};

DWORD run(const fs::path& dir, PSID sid, const wstring& args, const fs::path& guard = {}) {
    const bool testBoundary = !guard.empty();
    auto exe = dir / (testBoundary ? L"IsolationProbe.exe" : L"lark-cli.exe");
    wstring command = L"\"" + exe.wstring() + L"\" " + args;
    wstring env = environment(dir);
    auto job = handle(CreateJobObjectW(nullptr, nullptr), "job");
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION info{};
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
    info.BasicLimitInformation.ActiveProcessLimit = 1;
    check(SetInformationJobObject(job.get(), JobObjectExtendedLimitInformation, &info, sizeof(info)), "limits");

    SECURITY_ATTRIBUTES inherit{sizeof(inherit), nullptr, TRUE};
    auto input = handle(CreateFileW((dir / "fixture.in").c_str(), GENERIC_READ, FILE_SHARE_READ, &inherit,
                                    OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr), "stdin");
    auto output = handle(CreateFileW((dir / "out").c_str(), GENERIC_WRITE, 0, &inherit,
                                     CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr), "stdout");
    auto error = handle(CreateFileW((dir / "err").c_str(), GENERIC_WRITE, 0, &inherit,
                                    CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr), "stderr");
    HANDLE allowed[] = {input.get(), output.get(), error.get()};
    SECURITY_CAPABILITIES caps{};
    caps.AppContainerSid = sid;
    Attributes attributes(sid ? 2 : 1);
    attributes.add(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, allowed);
    if (sid) attributes.add(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, caps);
    STARTUPINFOEXW startup{};
    startup.StartupInfo.cb = sizeof(startup);
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = allowed[0];
    startup.StartupInfo.hStdOutput = allowed[1];
    startup.StartupInfo.hStdError = allowed[2];
    startup.lpAttributeList = attributes.list;
    PROCESS_INFORMATION pi{};
    constexpr DWORD flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT |
                            CREATE_SUSPENDED | CREATE_NO_WINDOW;
    check(CreateProcessW(exe.c_str(), command.data(), nullptr, nullptr, TRUE, flags, env.data(),
                         dir.c_str(), &startup.StartupInfo, &pi), testBoundary ? "start_guard" : "start_cli");
    auto process = handle(pi.hProcess, "process");
    auto thread = handle(pi.hThread, "thread");
    if (!AssignProcessToJobObject(job.get(), process.get())) {
        DWORD code = GetLastError();
        TerminateProcess(process.get(), 1);
        throw Error{"assign_job", code};
    }
    check(ResumeThread(thread.get()) != DWORD(-1), "resume");
    if (testBoundary) {
        for (int i = 0; i < 200 && !fs::exists(dir / "boundary.ok"); ++i) {
            if (WaitForSingleObject(process.get(), 50) == WAIT_OBJECT_0) break;
        }
        if (!fs::exists(dir / "boundary.ok") || WaitForSingleObject(process.get(), 0) != WAIT_TIMEOUT) {
            DWORD code = 0;
            GetExitCodeProcess(process.get(), &code);
            throw Error{"file_boundary", code};
        }
        job.reset();
        if (WaitForSingleObject(process.get(), 5000) != WAIT_OBJECT_0) throw Error{"kill_on_close", WAIT_TIMEOUT};
        return 0;
    }
    if (WaitForSingleObject(process.get(), 20000) != WAIT_OBJECT_0) throw Error{"cli_timeout", WAIT_TIMEOUT};
    DWORD code = 0;
    check(GetExitCodeProcess(process.get(), &code), "exit_code");
    return code;
}

std::string readOutput(const fs::path& filename) {
    std::ifstream input(filename, std::ios::binary);
    std::string data(32768, '\0');
    input.read(data.data(), static_cast<std::streamsize>(data.size()));
    data.resize(static_cast<size_t>(input.gcount()));
    return data;
}

const char* reason(const fs::path& dir) {
    const auto text = readOutput(dir / "err") + readOutput(dir / "out");
    for (const char* label : {"registry create/open failed", "registry set failed", "registry open for read failed",
        "dpapi protect failed", "DPoP key storage is unavailable", "Access is denied", "failed to save config",
        "failed to load config", "stdin is empty"}) {
        if (text.find(label) != std::string::npos) return label;
    }
    return "unclassified";
}

bool cli(const fs::path& dir, PSID sid, const fs::path& receipts, std::ostream& out) {
    const std::string label = sid ? "container" : "ordinary";
    fs::create_directories(dir / "config");
    fs::create_directories(dir / "logs");
    const auto fixture = dir / "fixture.in";
    std::ofstream(fixture) << "vesivo-disposable-" << label << "-example\n";
    const auto step = [&](const char* name, const wchar_t* args) {
        const auto code = run(dir, sid, args);
        out << ",\"" << label << "_" << name << "\":" << code;
        if (code != 0) out << ",\"" << label << "_error\":\"" << reason(dir) << "\"";
        return code == 0;
    };
    if (!step("profile", L"profile add --name vesivo --app-id cli_0000000000000000 --app-secret-stdin --brand feishu --use"))
        return false;
    // Profile creation must not leave the synthetic secret verbatim in config.
    const auto config = dir / "config" / "config.json";
    if (!fs::is_regular_file(config) || readOutput(config).find("vesivo-disposable-") != std::string::npos)
        throw Error{"profile_storage", 0};
    std::ofstream(fixture, std::ios::trunc).close();
    if (!step("dpop", L"config set dpop required")) return false;
    if (!step("readback", L"auth status --json")) return false; // local only, no --verify
    fs::copy_file(dir / "out", receipts / (label + ".status"));
    return true;
}

int wmain(int argc, wchar_t** argv) {
    if (argc == 3 && wstring(argv[1]) == L"--boundary") return boundary(argv[2]);
    if (argc != 2) return 2;
    const fs::path receipts(argv[1]);
    if (!fs::is_empty(receipts)) return 2;
    std::ofstream out(receipts / "isolation.json");
    out << "{\"scope\":\"synthetic_official_cli\"";
    bool ok = false;
    try {
        wchar_t username[128] = {};
        DWORD count = 128;
        check(GetUserNameW(username, &count), "user");
        if (wstring(username).rfind(L"Vesivo", 0) != 0 || IsUserAnAdmin() || hasHostStore())
            throw Error{"requires_empty_test_account", 0};
        out << ",\"elevated\":false";
        PWSTR local = nullptr;
        verify(SHGetKnownFolderPath(FOLDERID_LocalAppData, KF_FLAG_CREATE, nullptr, &local), "user_folder");
        const auto normal = fs::path(local) / "Vesivo-P0";
        CoTaskMemFree(local);
        if (!fs::create_directory(normal)) throw Error{"fresh_directory", 0};
        const auto guard = normal / "private.marker";
        std::ofstream(guard) << "ordinary-user-only";
        if (readOutput(guard) != "ordinary-user-only") throw Error{"marker_control", 0};
        Profile profile;
        const auto isolated = profile.directory();
        if (!fs::create_directories(isolated)) throw Error{"fresh_profile", 0};
        for (const auto& dir : {normal, isolated}) fs::copy_file("lark-cli.exe", dir / "lark-cli.exe");
        fs::copy_file("IsolationProbe.exe", isolated / "IsolationProbe.exe");
        std::ofstream(isolated / "fixture.in").close();
        run(isolated, profile.sid, L"--boundary \"" + guard.wstring() + L"\"", guard);
        out << ",\"appcontainer_file_boundary\":true,\"job_kill_on_close\":true";

        // The CLI must work inside the profile without creating the ordinary
        // user's registry store. The unrestricted control must create that store.
        const bool inBox = cli(isolated, profile.sid, receipts, out);
        const bool separate = !hasHostStore();
        out << ",\"host_registry_untouched\":" << std::boolalpha << separate;
        const bool control = cli(normal, nullptr, receipts, out);
        const bool stored = hasHostStore();
        out << ",\"host_store_control\":" << stored;
        ok = inBox && separate && control && stored;
    } catch (const Error& e) {
        out << ",\"step\":\"" << e.step << "\",\"error_code\":" << e.code;
    } catch (const fs::filesystem_error& e) {
        out << ",\"step\":\"fixture_files\",\"error_code\":" << e.code().value();
    }
    out << ",\"status\":\"" << (ok ? "passed" : "failed") << "\"}";
    return ok ? 0 : 1;
}
