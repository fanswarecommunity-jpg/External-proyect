#include "executor.hpp"
#include "offsets.hpp"

#include <Windows.h>
#include <atomic>
#include <cctype>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string>
#include <thread>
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
std::thread g_worker;
std::mutex g_cfg_mutex;
ExecutorConfig g_cfg{};

bool is_valid_ptr(uintptr_t addr) {
    if (addr < kMinUserPtr || addr > kMaxUserPtr) {
        return false;
    }
    MEMORY_BASIC_INFORMATION mbi{};
    if (VirtualQuery(reinterpret_cast<LPCVOID>(addr), &mbi, sizeof(mbi)) == 0) {
        return false;
    }
    if (mbi.State != MEM_COMMIT) {
        return false;
    }
    const DWORD prot = mbi.Protect & 0xFF;
    return prot != PAGE_NOACCESS && prot != PAGE_EXECUTE;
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
// Note: luaVM_load / luau_load / Task::spawn calling conventions & exact struct layouts
// should be verified against the target build (0.751.0.7511602) before live execution.
using FnGetLuaStateForInstance = uintptr_t(__fastcall*)(uintptr_t script_context, uint64_t* identity_out, uintptr_t script_inst);
using FnLuaVmLoad = int(__fastcall*)(uintptr_t L, const std::string* chunk_name, const char* bytecode, size_t len, int env);
using FnTaskSpawn = int(__fastcall*)(uintptr_t L);
using FnRbxSpawn = int(__fastcall*)(uintptr_t L);

uintptr_t resolve_lua_state(uintptr_t sc, uint64_t identity) {
    if (!is_valid_ptr(sc)) {
        return 0;
    }
    auto get_state = reinterpret_cast<FnGetLuaStateForInstance>(Offsets::RobloxThread::GetLuaStateForInstance);
    uint64_t id = identity;
    uintptr_t L = get_state(sc, &id, 0);
    if (!is_valid_ptr(L)) {
        return 0;
    }
    // Elevate thread identity if IdentityPtr is valid.
    uintptr_t id_ptr = 0;
    if (safe_read(Offsets::RobloxThread::IdentityPtr, id_ptr) && is_valid_ptr(id_ptr)) {
        // Identity storage is build-specific; keep guarded.
    }
    return L;
}

std::string json_escape(const std::string& s) {
    std::string out;
    out.reserve(s.size() + 16);
    for (char c : s) {
        switch (c) {
        case '"': out += "\\\""; break;
        case '\\': out += "\\\\"; break;
        case '\n': out += "\\n"; break;
        case '\r': out += "\\r"; break;
        case '\t': out += "\\t"; break;
        default: out += c; break;
        }
    }
    return out;
}

std::string extract_json_string(const std::string& json, const char* key) {
    std::string needle = std::string("\"") + key + "\"";
    auto pos = json.find(needle);
    if (pos == std::string::npos) return {};
    pos = json.find(':', pos + needle.size());
    if (pos == std::string::npos) return {};
    pos = json.find('"', pos + 1);
    if (pos == std::string::npos) return {};
    std::string val;
    for (size_t i = pos + 1; i < json.size(); ++i) {
        char c = json[i];
        if (c == '\\' && i + 1 < json.size()) {
            char next = json[++i];
            if (next == 'n') val += '\n';
            else if (next == 'r') val += '\r';
            else if (next == 't') val += '\t';
            else val += next;
        } else if (c == '"') {
            break;
        } else {
            val += c;
        }
    }
    return val;
}

int extract_json_int(const std::string& json, const char* key, int fallback) {
    std::string needle = std::string("\"") + key + "\"";
    auto pos = json.find(needle);
    if (pos == std::string::npos) return fallback;
    pos = json.find(':', pos + needle.size());
    if (pos == std::string::npos) return fallback;
    ++pos;
    while (pos < json.size() && std::isspace(static_cast<unsigned char>(json[pos]))) ++pos;
    return std::atoi(json.c_str() + pos);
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
            R"({"ok":true,"version":"%s","hash":"%s","message":"Connected (DM=0x%llX, SC=0x%llX)"})",
            Offsets::LiveChannel,
            Offsets::LiveHash,
            static_cast<unsigned long long>(dm),
            static_cast<unsigned long long>(sc)
        );
        return std::string(buf) + "\n";
    }

    if (op == "config") {
        std::lock_guard<std::mutex> lock(g_cfg_mutex);
        g_cfg.identity = static_cast<uint8_t>(extract_json_int(line, "identity", g_cfg.identity));
        g_cfg.auto_exec = line.find("\"auto_exec\":true") != std::string::npos;
        return R"({"ok":true,"message":"Config updated."})" "\n";
    }

    if (op == "exec") {
        const std::string code = extract_json_string(line, "code");
        const std::string chunk = extract_json_string(line, "chunk");
        const int identity = extract_json_int(line, "identity", 8);

        if (code.empty()) {
            return R"({"ok":false,"message":"Empty script."})" "\n";
        }

        const uintptr_t dm = resolve_datamodel();
        const uintptr_t sc = resolve_script_context(dm);
        if (!dm || !sc) {
            return R"({"ok":false,"message":"DataModel or ScriptContext not ready (join a game first)."})" "\n";
        }

#ifdef CRYP3D_HAS_LUAU_COMPILER
        const std::string bytecode = Luau::compile(code);
        if (bytecode.empty()) {
            return R"({"ok":false,"message":"Luau::compile returned empty bytecode."})" "\n";
        }
        const uintptr_t L = resolve_lua_state(sc, static_cast<uint64_t>(identity));
        if (!L) {
            return R"({"ok":false,"message":"Failed to resolve lua_State from ScriptContext."})" "\n";
        }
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

void pipe_loop() {
    while (g_running.load(std::memory_order_acquire)) {
        HANDLE pipe = CreateNamedPipeA(
            kPipeName,
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            1,
            65536,
            65536,
            0,
            nullptr
        );
        if (pipe == INVALID_HANDLE_VALUE) {
            Sleep(250);
            continue;
        }

        const BOOL connected = ConnectNamedPipe(pipe, nullptr) ? TRUE : (GetLastError() == ERROR_PIPE_CONNECTED);
        if (connected && g_running.load(std::memory_order_acquire)) {
            std::string acc;
            char buf[4096];
            DWORD read_bytes = 0;
            while (ReadFile(pipe, buf, sizeof(buf), &read_bytes, nullptr) && read_bytes > 0) {
                acc.append(buf, read_bytes);
                auto nl = acc.find('\n');
                if (nl != std::string::npos) {
                    const std::string line = acc.substr(0, nl);
                    acc.erase(0, nl + 1);
                    const std::string resp = handle_command(line);
                    DWORD written = 0;
                    WriteFile(pipe, resp.data(), static_cast<DWORD>(resp.size()), &written, nullptr);
                    FlushFileBuffers(pipe);
                }
            }
        }
        DisconnectNamedPipe(pipe);
        CloseHandle(pipe);
    }
}

} // namespace

void start_pipe_server() {
    if (g_running.exchange(true, std::memory_order_acq_rel)) {
        return;
    }
    g_worker = std::thread(pipe_loop);
}

void stop_pipe_server() {
    if (!g_running.exchange(false, std::memory_order_acq_rel)) {
        return;
    }
    if (g_worker.joinable()) {
        g_worker.detach();
    }
}

} // namespace cryp3d::internal
