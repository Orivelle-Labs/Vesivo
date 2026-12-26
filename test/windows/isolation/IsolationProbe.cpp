// P0 only. The caller creates a disposable local account with an empty profile.
// No live login, arbitrary commands or host credentials. Only offline CLI operations.
#define _WIN32_WINNT 0x0A00
#define NOMINMAX
#include <windows.h>
#include <userenv.h>
#include <ncrypt.h>
#pragma comment(lib, "ncrypt.lib")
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
        {L"LARKSUITE_CLI_DATA_DIR", dir / "data"},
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

// This is a positive control for user-scoped KSP persistence, separate
// from the CLI's own DPoP self-test (which does not expose its provider).
void userKey(const wstring& action) {
    constexpr auto name = L"Vesivo.P0.DisposableUserKey";
    NCRYPT_PROV_HANDLE provider = 0;
    NCRYPT_KEY_HANDLE key = 0;
    auto status = NCryptOpenStorageProvider(&provider, MS_KEY_STORAGE_PROVIDER, 0);
    if (status != ERROR_SUCCESS) throw Error{"ksp_provider", static_cast<DWORD>(status)};
    if (action == L"create") {
        // Do not overwrite. Creating this same name in two different accounts
        // should succeed even while the other account's key is live.
        status = NCryptCreatePersistedKey(provider, &key, NCRYPT_ECDSA_P256_ALGORITHM, name, 0, 0);
        if (status == ERROR_SUCCESS) status = NCryptFinalizeKey(key, NCRYPT_SILENT_FLAG);
    } else {
        status = NCryptOpenKey(provider, &key, name, 0, NCRYPT_SILENT_FLAG);
        if (action == L"remove" && status == ERROR_SUCCESS) {
            status = NCryptDeleteKey(key, 0);
            if (status == ERROR_SUCCESS) key = 0;
        } else if (action == L"empty") {
            status = (status == NTE_BAD_KEYSET || status == NTE_NOT_FOUND) ? ERROR_SUCCESS : NTE_FAIL;
        }
    }
    if (key) NCryptFreeObject(key);
    NCryptFreeObject(provider);
    if (status != ERROR_SUCCESS) throw Error{"user_ksp", static_cast<DWORD>(status)};
}

// Inspect the existence of the synthetic item only. The CLI may retain a
// separate software signer unlock entry, so a key count is not sufficient.
bool hasFixtureItem() {
    DWORD bytes = 0;
    const LSTATUS rc = RegGetValueW(HKEY_CURRENT_USER, L"Software\\LarkCli\\keychain\\lark-cli",
        L"YXBwc2VjcmV0OmNsaV8wMDAwMDAwMDAwMDAwMDAw", RRF_RT_REG_SZ, nullptr, nullptr, &bytes);
    if (rc == ERROR_FILE_NOT_FOUND || rc == ERROR_PATH_NOT_FOUND) return false;
    if (rc != ERROR_SUCCESS || bytes <= sizeof(wchar_t)) throw Error{"fixture_item", static_cast<DWORD>(rc)};
    return true;
}

void requireAccount(const wstring& expected, bool service) {
    wchar_t name[128] = {};
    DWORD count = 128;
    check(GetUserNameW(name, &count), "user");
    if (IsUserAnAdmin() || (!service && (wstring(name).rfind(L"Vesivo", 0) != 0 || wstring(name).size() != 18)))
        throw Error{"requires_test_account", 0};
    HANDLE h = nullptr;
    check(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &h), "current_token");
    auto token = handle(h, "token");
    DWORD size = 0;
    GetTokenInformation(token.get(), TokenUser, nullptr, 0, &size);
    std::vector<BYTE> buffer(size);
    check(GetTokenInformation(token.get(), TokenUser, buffer.data(), size, &size), "user_sid");
    LPWSTR sid = nullptr;
    check(ConvertSidToStringSidW(reinterpret_cast<TOKEN_USER*>(buffer.data())->User.Sid, &sid), "sid_text");
    const bool equal = expected == sid;
    LocalFree(sid);
    if (!equal) throw Error{"wrong_account", 0};
}

void runCli(const fs::path& dir, const fs::path& receipts, const wstring& action, std::ostream& out) {
    auto step = [&](const char* stage, const wchar_t* args) {
        DWORD code = run(dir, nullptr, args);
        if (code) {
            out << ",\"cli_error\":\"" << reason(dir) << "\"";
            throw Error{stage, code};
        }
    };
    if (action == L"empty") {
        step("empty_list", L"profile list");
        if (hasFixtureItem()) throw Error{"residual_item", 0};
        fs::copy_file(dir / "out", receipts / "list.json");
        userKey(action);
        return;
    }
    if (action == L"create") {
        if (hasFixtureItem()) throw Error{"preexisting_item", 0};
        std::ofstream(dir / "fixture.in") << "vesivo-disposable-" << GetCurrentProcessId() << "-example\n";
        step("profile", L"profile add --name vesivo --app-id cli_0000000000000000 --app-secret-stdin --brand feishu --use");
        std::ofstream(dir / "fixture.in", std::ios::trunc).close();
        const auto config = dir / "config" / "config.json";
        if (!fs::is_regular_file(config) || readOutput(config).find("vesivo-disposable-") != std::string::npos)
            throw Error{"profile_storage", 0};
        step("dpop_probe", L"config set dpop required");
    }
    if (!hasFixtureItem()) throw Error{"missing_item", 0};
    step("readback", L"auth status --json");
    fs::copy_file(dir / "out", receipts / "auth.json");
    userKey(action);
    if (action == L"remove") {
        // The controlling script has just checked the sole synthetic profile.
        step("remove", L"config remove");
        if (hasFixtureItem()) throw Error{"delete_item", 0};
        // 1.0.100 saves an empty Apps list, but LoadMultiAppConfig rejects
        // that tombstone. Validate its exact contents, then complete the
        // app-owned local reset before asking the CLI to reopen the slot.
        const auto empty = dir / "config" / "config.json";
        if (readOutput(empty) != "{\n  \"apps\": []\n}\n" || !fs::remove(empty))
            throw Error{"empty_config", 0};
    }
    step("list", L"profile list");
    fs::copy_file(dir / "out", receipts / "list.json");
}

void containerControl(const fs::path& normal, std::ostream& out) {
    const auto guard = normal / "private.marker";
    std::ofstream(guard) << "ordinary-user-only";
    if (readOutput(guard) != "ordinary-user-only") throw Error{"marker_control", 0};
    Profile profile;
    const auto isolated = profile.directory();
    if (!fs::create_directories(isolated)) throw Error{"fresh_profile", 0};
    fs::copy_file("IsolationProbe.exe", isolated / "IsolationProbe.exe");
    std::ofstream(isolated / "fixture.in").close();
    run(isolated, profile.sid, L"--boundary \"" + guard.wstring() + L"\"", guard);
    out << ",\"appcontainer_file_boundary\":true,\"job_kill_on_close\":true";
}

int probe(const fs::path& receipts, const wstring& sid, const wstring& action,
          const fs::path& marker, bool first, bool service) {
    if (!fs::is_empty(receipts) || (action != L"create" && action != L"verify" &&
        action != L"remove" && action != L"empty")) return 2;
    std::ofstream out(receipts / "isolation.json");
    out << "{\"scope\":\"dedicated_account\"";
    bool ok = false;
    try {
        requireAccount(sid, service);
        out << ",\"elevated\":false,\"expected_identity\":true";
        for (DWORD access : {DWORD(GENERIC_READ), DWORD(GENERIC_WRITE)}) {
            HANDLE other = CreateFileW(marker.c_str(), access, FILE_SHARE_READ, nullptr,
                                       OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
            if (other != INVALID_HANDLE_VALUE) { CloseHandle(other); throw Error{"cross_account_access", 0}; }
            if (GetLastError() != ERROR_ACCESS_DENIED) throw Error{"cross_account_control", GetLastError()};
        }
        out << ",\"other_directory_denied\":true";
        PWSTR local = nullptr;
        verify(SHGetKnownFolderPath(FOLDERID_LocalAppData, KF_FLAG_CREATE, nullptr, &local), "user_folder");
        const auto dir = fs::path(local) / "Vesivo-P0";
        CoTaskMemFree(local);
        if (first) {
            if (action != L"create" || hasHostStore() || !fs::create_directory(dir))
                throw Error{"fresh_account", 0};
            fs::create_directories(dir / "config");
            fs::create_directories(dir / "logs");
            fs::copy_file("lark-cli.exe", dir / "lark-cli.exe");
            if (!service) containerControl(dir, out);
        } else if (!fs::is_regular_file(dir / "lark-cli.exe") || (!service && !fs::exists(dir / "private.marker"))) {
            throw Error{"missing_user_profile", 0};
        }
        runCli(dir, receipts, action, out);
        ok = true;
    } catch (const Error& e) {
        out << ",\"step\":\"" << e.step << "\",\"error_code\":" << e.code;
    } catch (const fs::filesystem_error& e) {
        out << ",\"step\":\"fixture_files\",\"error_code\":" << e.code().value();
    }
    out << ",\"status\":\"" << (ok ? "passed" : "failed") << "\"}";
    return ok ? 0 : 1;
}

// Feasibility check for a passwordless, on-demand service. The interactive
// account can only request one of these four offline operations. Paths and
// service identity come from the administrator's installation, never the client.
namespace service {
    wstring name, sid;
    fs::path root;
    void WINAPI control(DWORD) {}

    void WINAPI main(DWORD count, wchar_t** params) {
        auto reporter = RegisterServiceCtrlHandlerW(name.c_str(), control);
        if (!reporter) return;
        SERVICE_STATUS status{SERVICE_WIN32_OWN_PROCESS, SERVICE_RUNNING, 0, 0, 0, 0, 0};
        if (!SetServiceStatus(reporter, &status)) return;
        int code = 2;
        if (count == 2) {
            const wstring action(params[1]);
            if (action == L"create" || action == L"verify" || action == L"remove" || action == L"empty") {
                auto receipts = root / "service" / action;
                auto marker = root / "desktop" / "private.marker";
                code = probe(receipts, sid, action, marker, action == L"create", true);
            }
        }
        status.dwCurrentState = SERVICE_STOPPED;
        status.dwWin32ExitCode = code ? ERROR_SERVICE_SPECIFIC_ERROR : 0;
        status.dwServiceSpecificExitCode = code;
        SetServiceStatus(reporter, &status);
    }

    int start(const wstring& instance) {
        if (instance.size() != 18 || instance.rfind(L"Vesivo", 0) != 0) return 2;
        name = instance;
        wchar_t binary[MAX_PATH] = {}, domain[256] = {};
        const auto n = GetModuleFileNameW(nullptr, binary, MAX_PATH);
        if (!n || n >= MAX_PATH) return 2;
        auto bin = fs::path(binary).parent_path();
        root = bin.parent_path();
        if (!SetCurrentDirectoryW(bin.c_str())) return 2;
        BYTE bytes[SECURITY_MAX_SID_SIZE] = {};
        DWORD size = sizeof(bytes), length = 256;
        SID_NAME_USE kind{};
        LPWSTR text = nullptr;
        if (!LookupAccountNameW(nullptr, (L"NT SERVICE\\" + name).c_str(), bytes, &size, domain, &length, &kind)
            || !ConvertSidToStringSidW(bytes, &text)) return 2;
        sid = text;
        LocalFree(text);
        if (sid.rfind(L"S-1-5-80-", 0) != 0) return 2;
        SERVICE_TABLE_ENTRYW table[] = {{name.data(), main}, {nullptr, nullptr}};
        return StartServiceCtrlDispatcherW(table) ? 0 : 2;
    }
}

int wmain(int argc, wchar_t** argv) {
    if (argc == 3 && wstring(argv[1]) == L"--boundary") return boundary(argv[2]);
    if (argc == 3 && wstring(argv[1]) == L"--service") return service::start(argv[2]);
    if (argc != 6 || (wstring(argv[5]) != L"first" && wstring(argv[5]) != L"again")) return 2;
    return probe(argv[1], argv[2], argv[3], argv[4], wstring(argv[5]) == L"first", false);
}
