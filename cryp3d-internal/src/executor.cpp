#include "executor.hpp"
#include "env.hpp"
#include "offsets.hpp"

#include <Windows.h>
#include <atomic>
#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

#ifdef CRYP3D_HAS_LUAU_COMPILER
#include "Luau/Compiler.h"
#endif

namespace cryp3d::internal {

namespace {

constexpr const char* kPipeName = R"(\\.\pipe\Cryp3dExecutor)";
constexpr uintptr_t kMinUserPtr = 0x10000;
constexpr uintptr_t kMaxUserPtr = 0x7FFFFFFFFFFF;

std::atomic<bool> g_running{false};
HANDLE g_worker_thread = nullptr;
HANDLE g_stop_event = nullptr;
std::mutex g_cfg_mutex;
ExecutorConfig g_cfg{};

void write_diag(const char* msg) {
    char dir[MAX_PATH]{};
    DWORD n = GetTempPathA(MAX_PATH, dir);
    if (n == 0 || n >= MAX_PATH) {
        return;
    }
    char path[MAX_PATH]{};
    std::snprintf(path, sizeof(path), "%scryp3d_internal.log", dir);
    HANDLE f = CreateFileA(path, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE) {
        return;
    }
    DWORD written = 0;
    WriteFile(f, msg, static_cast<DWORD>(std::strlen(msg)), &written, nullptr);
    WriteFile(f, "\r\n", 2, &written, nullptr);
    CloseHandle(f);
}

bool is_valid_ptr(uintptr_t addr) {
    if (addr < kMinUserPtr || addr > kMaxUserPtr) {
        return false;
    }
    MEMORY_BASIC_INFORMATION mbi{};
    if (VirtualQuery(reinterpret_cast<LPCVOID>(addr), &mbi, sizeof(mbi)) == 0) {
        return false;
    }
    if (mbi.State != MEM_COMMIT || (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0) {
        return false;
    }
    const DWORD prot = mbi.Protect & 0xFF;
    return prot != PAGE_NOACCESS && prot != PAGE_EXECUTE;
}

bool is_executable_ptr(uintptr_t addr) {
    if (addr < kMinUserPtr || addr > kMaxUserPtr) {
        return false;
    }
    MEMORY_BASIC_INFORMATION mbi{};
    if (VirtualQuery(reinterpret_cast<LPCVOID>(addr), &mbi, sizeof(mbi)) == 0) {
        return false;
    }
    if (mbi.State != MEM_COMMIT || (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0) {
        return false;
    }
    const DWORD prot = mbi.Protect & 0xFF;
    return prot == PAGE_EXECUTE || prot == PAGE_EXECUTE_READ ||
           prot == PAGE_EXECUTE_READWRITE || prot == PAGE_EXECUTE_WRITECOPY;
}

template <typename T>
bool safe_read(uintptr_t addr, T& out) {
    if (!is_valid_ptr(addr) || !is_valid_ptr(addr + sizeof(T) - 1)) {
        return false;
    }
    std::memcpy(&out, reinterpret_cast<const void*>(addr), sizeof(T));
    return true;
}

uintptr_t resolve_datamodel() {
    uintptr_t fake_dm = 0;
    if (!safe_read(Offsets::FakeDataModel::Pointer, fake_dm) || !is_valid_ptr(fake_dm)) {
        return 0;
    }
    uintptr_t dm = 0;
    if (!safe_read(fake_dm + Offsets::FakeDataModel::RealDataModel, dm) || !is_valid_ptr(dm)) {
        return 0;
    }
    return dm;
}

uintptr_t resolve_script_context(uintptr_t dm) {
    if (!is_valid_ptr(dm)) {
        return 0;
    }
    uintptr_t sc = 0;
    if (!safe_read(dm + Offsets::DataModel::ScriptContext, sc) || !is_valid_ptr(sc)) {
        return 0;
    }
    return sc;
}

// Function prototypes matching Offsets::RobloxThread / Offsets::Luau / Offsets::Task (x64 MSVC).
// Note: luaVM_load / Task::spawn calling conventions & bytecode encoding
// must match the target build (0.751.0.7511602).
using FnGetLuaStateForInstance = uintptr_t(__fastcall*)(uintptr_t script_context, uint64_t* identity_out, uintptr_t script_inst);
using FnLuaVmLoad = int(__fastcall*)(uintptr_t L, const std::string* chunk_name, const char* bytecode, size_t len, int env);
using FnTaskSpawn = int(__fastcall*)(uintptr_t L);

uintptr_t resolve_lua_state(uintptr_t sc, uint64_t identity) {
    if (!is_valid_ptr(sc) || !is_executable_ptr(Offsets::RobloxThread::GetLuaStateForInstance)) {
        return 0;
    }
    auto get_state = reinterpret_cast<FnGetLuaStateForInstance>(Offsets::RobloxThread::GetLuaStateForInstance);
    uint64_t id = identity;
    uintptr_t L = get_state(sc, &id, 0);
    if (!is_valid_ptr(L)) {
        return 0;
    }
    return L;
}

std::string json_escape(const std::string& s) {
    std::string out;
    out.reserve(s.size() + 16);
    for (unsigned char c : s) {
        switch (c) {
        case '"': out += "\\\""; break;
        case '\\': out += "\\\\"; break;
        case '\b': out += "\\b"; break;
        case '\f': out += "\\f"; break;
        case '\n': out += "\\n"; break;
        case '\r': out += "\\r"; break;
        case '\t': out += "\\t"; break;
        default:
            if (c < 0x20) {
                char buf[7];
                std::snprintf(buf, sizeof(buf), "\\u%04x", c);
                out += buf;
            } else {
                out += static_cast<char>(c);
            }
            break;
        }
    }
    return out;
}

void append_utf8(std::string& out, uint32_t cp) {
    if (cp <= 0x7F) {
        out += static_cast<char>(cp);
    } else if (cp <= 0x7FF) {
        out += static_cast<char>(0xC0 | ((cp >> 6) & 0x1F));
        out += static_cast<char>(0x80 | (cp & 0x3F));
    } else if (cp <= 0xFFFF) {
        out += static_cast<char>(0xE0 | ((cp >> 12) & 0x0F));
        out += static_cast<char>(0x80 | ((cp >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (cp & 0x3F));
    } else {
        out += static_cast<char>(0xF0 | ((cp >> 18) & 0x07));
        out += static_cast<char>(0x80 | ((cp >> 12) & 0x3F));
        out += static_cast<char>(0x80 | ((cp >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (cp & 0x3F));
    }
}

bool parse_json_string_at(const std::string& json, size_t& pos, std::string& out) {
    if (pos >= json.size() || json[pos] != '"') {
        return false;
    }
    ++pos;
    out.clear();
    while (pos < json.size()) {
        char c = json[pos++];
        if (c == '"') {
            return true;
        }
        if (c == '\\' && pos < json.size()) {
            char next = json[pos++];
            switch (next) {
            case '"': out += '"'; break;
            case '\\': out += '\\'; break;
            case '/': out += '/'; break;
            case 'b': out += '\b'; break;
            case 'f': out += '\f'; break;
            case 'n': out += '\n'; break;
            case 'r': out += '\r'; break;
            case 't': out += '\t'; break;
            case 'u':
                if (pos + 4 <= json.size()) {
                    char hex[5]{json[pos], json[pos + 1], json[pos + 2], json[pos + 3], '\0'};
                    char* endp = nullptr;
                    unsigned long cp = std::strtoul(hex, &endp, 16);
                    if (endp == hex + 4) {
                        append_utf8(out, static_cast<uint32_t>(cp));
                        pos += 4;
                    }
                }
                break;
            default:
                out += next;
                break;
            }
        } else {
            out += c;
        }
    }
    return false;
}

void skip_ws(const std::string& s, size_t& pos) {
    while (pos < s.size() && std::isspace(static_cast<unsigned char>(s[pos]))) {
        ++pos;
    }
}

// Finds the value start position for a top-level key in a flat JSON object.
bool find_json_value(const std::string& json, const char* target_key, size_t& val_pos) {
    size_t pos = 0;
    skip_ws(json, pos);
    if (pos >= json.size() || json[pos] != '{') {
        return false;
    }
    ++pos;

    while (pos < json.size()) {
        skip_ws(json, pos);
        if (pos >= json.size() || json[pos] == '}') {
            return false;
        }
        if (json[pos] == ',') {
            ++pos;
            continue;
        }
        std::string key;
        if (!parse_json_string_at(json, pos, key)) {
            return false;
        }
        skip_ws(json, pos);
        if (pos >= json.size() || json[pos] != ':') {
            return false;
        }
        ++pos;
        skip_ws(json, pos);
        if (key == target_key) {
            val_pos = pos;
            return true;
        }
        // Skip this value cleanly so string contents cannot match later keys.
        if (pos >= json.size()) {
            return false;
        }
        if (json[pos] == '"') {
            std::string dummy;
            if (!parse_json_string_at(json, pos, dummy)) {
                return false;
            }
        } else if (json[pos] == '{' || json[pos] == '[') {
            int depth = 0;
            bool in_str = false;
            while (pos < json.size()) {
                char c = json[pos++];
                if (in_str) {
                    if (c == '\\' && pos < json.size()) ++pos;
                    else if (c == '"') in_str = false;
                } else {
                    if (c == '"') in_str = true;
                    else if (c == '{' || c == '[') ++depth;
                    else if (c == '}' || c == ']') {
                        if (--depth <= 0) break;
                    }
                }
            }
        } else {
            while (pos < json.size() && json[pos] != ',' && json[pos] != '}') {
                ++pos;
            }
        }
    }
    return false;
}

std::string extract_json_string(const std::string& json, const char* key) {
    size_t pos = 0;
    if (!find_json_value(json, key, pos)) {
        return {};
    }
    std::string out;
    if (!parse_json_string_at(json, pos, out)) {
        return {};
    }
    return out;
}

int extract_json_int(const std::string& json, const char* key, int fallback) {
    size_t pos = 0;
    if (!find_json_value(json, key, pos)) {
        return fallback;
    }
    char* endp = nullptr;
    long v = std::strtol(json.c_str() + pos, &endp, 10);
    if (endp == json.c_str() + pos) {
        return fallback;
    }
    return static_cast<int>(v);
}

bool extract_json_bool(const std::string& json, const char* key, bool fallback) {
    size_t pos = 0;
    if (!find_json_value(json, key, pos)) {
        return fallback;
    }
    if (json.compare(pos, 4, "true") == 0) return true;
    if (json.compare(pos, 5, "false") == 0) return false;
    return fallback;
}

std::string handle_command(const std::string& line) {
    const std::string op = extract_json_string(line, "op");
    if (op == "ping") {
        const uintptr_t dm = resolve_datamodel();
        const uintptr_t sc = resolve_script_context(dm);
        char buf[512];
        std::snprintf(
            buf,
            sizeof(buf),
            R"json({"ok":true,"version":"%s","hash":"%s","pid":%lu,"message":"Connected (DM=0x%llX, SC=0x%llX)"})json",
            Offsets::LiveChannel,
            Offsets::LiveHash,
            static_cast<unsigned long>(GetCurrentProcessId()),
            static_cast<unsigned long long>(dm),
            static_cast<unsigned long long>(sc)
        );
        return std::string(buf) + "\n";
    }

    if (op == "config") {
        std::lock_guard<std::mutex> lock(g_cfg_mutex);
        g_cfg.identity = static_cast<uint8_t>(extract_json_int(line, "identity", g_cfg.identity));
        g_cfg.auto_exec = extract_json_bool(line, "auto_exec", g_cfg.auto_exec);
        return R"({"ok":true,"message":"Config updated."})" "\n";
    }

    if (op == "exec") {
        const std::string code = extract_json_string(line, "code");
        const std::string chunk = extract_json_string(line, "chunk");
        int default_identity = 8;
        {
            std::lock_guard<std::mutex> lock(g_cfg_mutex);
            default_identity = g_cfg.identity;
        }
        const int identity = extract_json_int(line, "identity", default_identity);

        if (code.empty()) {
            return R"({"ok":false,"message":"Empty script."})" "\n";
        }

        const uintptr_t dm = resolve_datamodel();
        const uintptr_t sc = resolve_script_context(dm);
        if (!dm || !sc) {
            return R"({"ok":false,"message":"DataModel or ScriptContext not ready (join a game first)."})" "\n";
        }

#ifdef CRYP3D_HAS_LUAU_COMPILER
        if (!is_executable_ptr(Offsets::Luau::luaVM_load) || !is_executable_ptr(Offsets::Task::spawn)) {
            return R"({"ok":false,"message":"luaVM_load or Task::spawn address is invalid for this process."})" "\n";
        }
        const std::string full_source = env::luau_env_bootstrap() + "\n" + code;
        const std::string bytecode = Luau::compile(full_source);
        if (bytecode.empty()) {
            return R"({"ok":false,"message":"Luau::compile returned empty bytecode."})" "\n";
        }
        const uintptr_t L = resolve_lua_state(sc, static_cast<uint64_t>(identity));
        if (!L) {
            return R"({"ok":false,"message":"Failed to resolve lua_State from ScriptContext."})" "\n";
        }
        env::register_c_api_globals(L);
        auto vm_load = reinterpret_cast<FnLuaVmLoad>(Offsets::Luau::luaVM_load);
        auto task_spawn = reinterpret_cast<FnTaskSpawn>(Offsets::Task::spawn);
        const std::string chunk_name = chunk.empty() ? "@cryp3d" : ("@" + chunk);
        if (vm_load(L, &chunk_name, bytecode.data(), bytecode.size(), 0) != 0) {
            return R"({"ok":false,"message":"luaVM_load failed (bytecode encoding/signing mismatch)."})" "\n";
        }
        task_spawn(L);
        return std::string(R"({"ok":true,"message":"Executed )") + json_escape(chunk_name) + R"("})" + "\n";
#else
        (void)chunk;
        (void)identity;
        return R"({"ok":false,"message":"cryp3d_internal.dll built without Luau.Compiler (-DCRYP3D_LUAU_DIR). Offsets for luaVM_load and Task::spawn are wired, but Luau source compilation requires linking Luau.Compiler."})" "\n";
#endif
    }

    return R"({"ok":false,"message":"Unknown executor command."})" "\n";
}

DWORD WINAPI pipe_loop(LPVOID /*param*/) {
    write_diag("pipe_loop: entered");
    HANDLE io_event = CreateEventA(nullptr, TRUE, FALSE, nullptr);
    if (!io_event) {
        char buf[96];
        std::snprintf(buf, sizeof(buf), "pipe_loop: CreateEventA failed err=%lu", static_cast<unsigned long>(GetLastError()));
        write_diag(buf);
        return 1;
    }

    SECURITY_DESCRIPTOR sd{};
    SECURITY_ATTRIBUTES sa{};
    SECURITY_ATTRIBUTES* psa = nullptr;
    if (InitializeSecurityDescriptor(&sd, SECURITY_DESCRIPTOR_REVISION) &&
        SetSecurityDescriptorDacl(&sd, TRUE, nullptr, FALSE)) {
        sa.nLength = sizeof(sa);
        sa.lpSecurityDescriptor = &sd;
        sa.bInheritHandle = FALSE;
        psa = &sa;
    }

    bool logged_pipe_ok = false;
    while (g_running.load(std::memory_order_acquire)) {
        HANDLE pipe = CreateNamedPipeA(
            kPipeName,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            PIPE_UNLIMITED_INSTANCES,
            65536,
            65536,
            0,
            psa
        );
        if (pipe == INVALID_HANDLE_VALUE) {
            char buf[96];
            std::snprintf(buf, sizeof(buf), "pipe_loop: CreateNamedPipeA failed err=%lu", static_cast<unsigned long>(GetLastError()));
            write_diag(buf);
            if (WaitForSingleObject(g_stop_event, 250) == WAIT_OBJECT_0) {
                break;
            }
            continue;
        }
        if (!logged_pipe_ok) {
            write_diag("pipe_loop: CreateNamedPipeA ok");
            logged_pipe_ok = true;
        }

        OVERLAPPED ov{};
        ov.hEvent = io_event;
        ResetEvent(io_event);

        bool connected = false;
        if (ConnectNamedPipe(pipe, &ov)) {
            connected = true;
        } else {
            DWORD err = GetLastError();
            if (err == ERROR_PIPE_CONNECTED) {
                connected = true;
            } else if (err == ERROR_IO_PENDING) {
                HANDLE waits[2] = { g_stop_event, io_event };
                DWORD w = WaitForMultipleObjects(2, waits, FALSE, INFINITE);
                if (w == WAIT_OBJECT_0 + 1) {
                    DWORD dummy = 0;
                    connected = GetOverlappedResult(pipe, &ov, &dummy, FALSE) != FALSE;
                } else {
                    CancelIoEx(pipe, &ov);
                }
            }
        }

        if (connected && g_running.load(std::memory_order_acquire)) {
            std::string acc;
            char buf[4096];
            while (g_running.load(std::memory_order_acquire)) {
                OVERLAPPED rov{};
                rov.hEvent = io_event;
                ResetEvent(io_event);
                DWORD read_bytes = 0;
                BOOL ok = ReadFile(pipe, buf, sizeof(buf), &read_bytes, &rov);
                if (!ok) {
                    DWORD err = GetLastError();
                    if (err == ERROR_IO_PENDING) {
                        HANDLE waits[2] = { g_stop_event, io_event };
                        DWORD w = WaitForMultipleObjects(2, waits, FALSE, INFINITE);
                        if (w != WAIT_OBJECT_0 + 1 || !GetOverlappedResult(pipe, &rov, &read_bytes, FALSE)) {
                            CancelIoEx(pipe, &rov);
                            break;
                        }
                    } else {
                        break;
                    }
                }
                if (read_bytes == 0) {
                    break;
                }
                acc.append(buf, read_bytes);
                size_t nl = std::string::npos;
                while ((nl = acc.find('\n')) != std::string::npos) {
                    const std::string line = acc.substr(0, nl);
                    acc.erase(0, nl + 1);
                    const std::string resp = handle_command(line);

                    OVERLAPPED wov{};
                    wov.hEvent = io_event;
                    ResetEvent(io_event);
                    DWORD written = 0;
                    if (!WriteFile(pipe, resp.data(), static_cast<DWORD>(resp.size()), &written, &wov)) {
                        if (GetLastError() == ERROR_IO_PENDING) {
                            GetOverlappedResult(pipe, &wov, &written, TRUE);
                        }
                    }
                    FlushFileBuffers(pipe);
                }
            }
        }
        DisconnectNamedPipe(pipe);
        CloseHandle(pipe);
    }

    CloseHandle(io_event);
    return 0;
}

} // namespace

void start_pipe_server() {
    if (g_running.exchange(true, std::memory_order_acq_rel)) {
        write_diag("start_pipe_server: already running");
        return;
    }
    g_stop_event = CreateEventA(nullptr, TRUE, FALSE, nullptr);
    g_worker_thread = CreateThread(nullptr, 0, pipe_loop, nullptr, 0, nullptr);
    if (!g_worker_thread) {
        char buf[96];
        std::snprintf(buf, sizeof(buf), "start_pipe_server: CreateThread failed err=%lu", static_cast<unsigned long>(GetLastError()));
        write_diag(buf);
        g_running.store(false, std::memory_order_release);
        if (g_stop_event) {
            CloseHandle(g_stop_event);
            g_stop_event = nullptr;
        }
    } else {
        write_diag("start_pipe_server: CreateThread ok");
    }
}

void stop_pipe_server() {
    if (!g_running.exchange(false, std::memory_order_acq_rel)) {
        return;
    }
    if (g_stop_event) {
        SetEvent(g_stop_event);
    }
    if (g_worker_thread) {
        WaitForSingleObject(g_worker_thread, 1500);
        CloseHandle(g_worker_thread);
        g_worker_thread = nullptr;
    }
    if (g_stop_event) {
        CloseHandle(g_stop_event);
        g_stop_event = nullptr;
    }
}

} // namespace cryp3d::internal

extern "C" __declspec(dllexport) DWORD WINAPI Cryp3dEnsureServer(LPVOID /*param*/) {
    cryp3d::internal::start_pipe_server();
    return 1;
}
