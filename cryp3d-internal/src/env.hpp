#pragma once

#include <cstdint>
#include <map>
#include <string>
#include <vector>

namespace cryp3d::internal::env {

struct HttpRequest {
    std::string url;
    std::string method = "GET";
    std::map<std::string, std::string> headers;
    std::string body;
};

struct HttpResponse {
    bool success = false;
    int status_code = 0;
    std::string status_message;
    std::map<std::string, std::string> headers;
    std::string body;
    std::string error;
};

// Build-specific Luau C-API RVAs not yet present in include/offsets.hpp (0 = unset).
// To populate for build 0.751.0.7511602:
// 1. lua_pushcclosurek: xref string "too many upvalues" or "C stack overflow" in RobloxPlayerBeta.exe.
// 2. lua_setfield / lua_getfield: xref luaB_setmetatable / lua_getglobal callers.
// 3. lua_State::gt (global table offset): inspect lua_getglobal / lua_pushvalue(L, LUA_GLOBALSINDEX).
struct LuauCApiConfig {
    uintptr_t rva_lua_pushcclosurek = 0;
    uintptr_t rva_lua_setfield = 0;
    uintptr_t rva_lua_getfield = 0;
    uintptr_t rva_lua_tolstring = 0;
    uintptr_t off_lua_state_gt = 0;
};

// Sandboxed workspace filesystem (%LOCALAPPDATA%\Cryp3d\workspace).
std::string workspace_root();
bool fs_readfile(const std::string& rel_path, std::string& out_data, std::string& out_err);
bool fs_writefile(const std::string& rel_path, const std::string& data, std::string& out_err);
bool fs_appendfile(const std::string& rel_path, const std::string& data, std::string& out_err);
bool fs_listfiles(const std::string& rel_folder, std::vector<std::string>& out_entries, std::string& out_err);
bool fs_isfile(const std::string& rel_path);
bool fs_isfolder(const std::string& rel_path);
bool fs_makefolder(const std::string& rel_path, std::string& out_err);
bool fs_delfolder(const std::string& rel_path, std::string& out_err);
bool fs_delfile(const std::string& rel_path, std::string& out_err);

// WinHTTP request implementation.
HttpResponse http_request(const HttpRequest& req);

// Windows BCrypt hashing & Base64 helpers.
std::string base64_encode(const std::string& input);
bool base64_decode(const std::string& input, std::string& output);
bool crypt_hash(const std::string& algorithm, const std::string& data, std::string& out_hex, std::string& out_err);
bool crypt_random_bytes(size_t count, std::string& out_bytes);

// Clipboard & developer console.
bool set_clipboard(const std::string& text);
void rconsole_create();
void rconsole_print(const std::string& text);
void rconsole_clear();
void rconsole_destroy();

// Registers C-API globals on L if LuauCApiConfig offsets are populated; returns false if gated.
bool register_c_api_globals(uintptr_t L, const LuauCApiConfig& cfg = {});

// Returns the Luau bootstrap script that sets up pure-Luau UNC/sUNC compatibility globals.
const std::string& luau_env_bootstrap();

} // namespace cryp3d::internal::env
