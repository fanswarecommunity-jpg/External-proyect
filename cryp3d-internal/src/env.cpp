#include "env.hpp"

#include <Windows.h>
#include <bcrypt.h>
#include <winhttp.h>

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <sstream>

namespace cryp3d::internal::env {

namespace fs = std::filesystem;

namespace {

std::wstring utf8_to_wide(const std::string& s) {
    if (s.empty()) return {};
    int len = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), nullptr, 0);
    if (len <= 0) return {};
    std::wstring out(static_cast<size_t>(len), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), out.data(), len);
    return out;
}

std::string wide_to_utf8(const std::wstring& w) {
    if (w.empty()) return {};
    int len = WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()), nullptr, 0, nullptr, nullptr);
    if (len <= 0) return {};
    std::string out(static_cast<size_t>(len), '\0');
    WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()), out.data(), len, nullptr, nullptr);
    return out;
}

bool resolve_safe_path(const std::string& rel_path, fs::path& out_abs, std::string& out_err) {
    if (rel_path.empty()) {
        out_abs = fs::path(workspace_root());
        return true;
    }
    fs::path rel = fs::path(utf8_to_wide(rel_path)).lexically_normal();
    if (rel.is_absolute() || rel.has_root_name() || rel.has_root_directory()) {
        out_err = "Absolute paths are not allowed in workspace.";
        return false;
    }
    for (const auto& part : rel) {
        if (part == L"..") {
            out_err = "Path traversal ('..') is not allowed in workspace.";
            return false;
        }
    }
    fs::path root = fs::path(utf8_to_wide(workspace_root()));
    std::error_code ec;
    fs::create_directories(root, ec);
    out_abs = (root / rel).lexically_normal();
    return true;
}

struct WinHttpHandle {
    HINTERNET h = nullptr;
    ~WinHttpHandle() {
        if (h) WinHttpCloseHandle(h);
    }
};

} // namespace

std::string workspace_root() {
    wchar_t buf[MAX_PATH]{};
    DWORD n = GetEnvironmentVariableW(L"LOCALAPPDATA", buf, MAX_PATH);
    fs::path base = (n > 0 && n < MAX_PATH) ? fs::path(buf) : fs::temp_directory_path();
    fs::path ws = base / L"Cryp3d" / L"workspace";
    std::error_code ec;
    fs::create_directories(ws, ec);
    return wide_to_utf8(ws.wstring());
}

bool fs_readfile(const std::string& rel_path, std::string& out_data, std::string& out_err) {
    fs::path p;
    if (!resolve_safe_path(rel_path, p, out_err)) return false;
    std::ifstream f(p, std::ios::binary);
    if (!f) {
        out_err = "File not found: " + rel_path;
        return false;
    }
    std::ostringstream ss;
    ss << f.rdbuf();
    out_data = ss.str();
    return true;
}

bool fs_writefile(const std::string& rel_path, const std::string& data, std::string& out_err) {
    fs::path p;
    if (!resolve_safe_path(rel_path, p, out_err)) return false;
    std::error_code ec;
    if (p.has_parent_path()) {
        fs::create_directories(p.parent_path(), ec);
    }
    std::ofstream f(p, std::ios::binary | std::ios::trunc);
    if (!f) {
        out_err = "Cannot open file for writing: " + rel_path;
        return false;
    }
    f.write(data.data(), static_cast<std::streamsize>(data.size()));
    return f.good();
}

bool fs_appendfile(const std::string& rel_path, const std::string& data, std::string& out_err) {
    fs::path p;
    if (!resolve_safe_path(rel_path, p, out_err)) return false;
    std::error_code ec;
    if (p.has_parent_path()) {
        fs::create_directories(p.parent_path(), ec);
    }
    std::ofstream f(p, std::ios::binary | std::ios::app);
    if (!f) {
        out_err = "Cannot open file for appending: " + rel_path;
        return false;
    }
    f.write(data.data(), static_cast<std::streamsize>(data.size()));
    return f.good();
}

bool fs_listfiles(const std::string& rel_folder, std::vector<std::string>& out_entries, std::string& out_err) {
    fs::path p;
    if (!resolve_safe_path(rel_folder, p, out_err)) return false;
    std::error_code ec;
    if (!fs::is_directory(p, ec)) {
        out_err = "Not a directory: " + rel_folder;
        return false;
    }
    fs::path root = fs::path(utf8_to_wide(workspace_root()));
    out_entries.clear();
    for (const auto& entry : fs::directory_iterator(p, ec)) {
        fs::path rel = fs::relative(entry.path(), root, ec);
        if (!ec) {
            out_entries.push_back(wide_to_utf8(rel.generic_wstring()));
        }
    }
    return true;
}

bool fs_isfile(const std::string& rel_path) {
    fs::path p;
    std::string err;
    if (!resolve_safe_path(rel_path, p, err)) return false;
    std::error_code ec;
    return fs::is_regular_file(p, ec);
}

bool fs_isfolder(const std::string& rel_path) {
    fs::path p;
    std::string err;
    if (!resolve_safe_path(rel_path, p, err)) return false;
    std::error_code ec;
    return fs::is_directory(p, ec);
}

bool fs_makefolder(const std::string& rel_path, std::string& out_err) {
    fs::path p;
    if (!resolve_safe_path(rel_path, p, out_err)) return false;
    std::error_code ec;
    if (!fs::create_directories(p, ec) && ec) {
        out_err = ec.message();
        return false;
    }
    return true;
}

bool fs_delfolder(const std::string& rel_path, std::string& out_err) {
    if (rel_path.empty()) {
        out_err = "Refusing to delete workspace root.";
        return false;
    }
    fs::path p;
    if (!resolve_safe_path(rel_path, p, out_err)) return false;
    std::error_code ec;
    fs::remove_all(p, ec);
    if (ec) {
        out_err = ec.message();
        return false;
    }
    return true;
}

bool fs_delfile(const std::string& rel_path, std::string& out_err) {
    fs::path p;
    if (!resolve_safe_path(rel_path, p, out_err)) return false;
    std::error_code ec;
    if (!fs::remove(p, ec) && ec) {
        out_err = ec.message();
        return false;
    }
    return true;
}

HttpResponse http_request(const HttpRequest& req) {
    HttpResponse res;
    std::wstring wurl = utf8_to_wide(req.url);
    if (wurl.empty()) {
        res.error = "Empty URL";
        return res;
    }

    URL_COMPONENTS uc{};
    uc.dwStructSize = sizeof(uc);
    wchar_t host[256]{};
    wchar_t path[2048]{};
    uc.lpszHostName = host;
    uc.dwHostNameLength = 256;
    uc.lpszUrlPath = path;
    uc.dwUrlPathLength = 2048;

    if (!WinHttpCrackUrl(wurl.c_str(), static_cast<DWORD>(wurl.size()), 0, &uc)) {
        res.error = "Invalid URL";
        return res;
    }

    WinHttpHandle session{WinHttpOpen(L"Cryp3d/0.1.0", WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, nullptr, nullptr, 0)};
    if (!session.h) {
        res.error = "WinHttpOpen failed";
        return res;
    }

    WinHttpHandle connect{WinHttpConnect(session.h, host, uc.nPort, 0)};
    if (!connect.h) {
        res.error = "WinHttpConnect failed";
        return res;
    }

    std::wstring wmethod = utf8_to_wide(req.method.empty() ? "GET" : req.method);
    DWORD flags = (uc.nScheme == INTERNET_SCHEME_HTTPS) ? WINHTTP_FLAG_SECURE : 0;
    WinHttpHandle request{WinHttpOpenRequest(connect.h, wmethod.c_str(), path[0] ? path : L"/", nullptr, WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, flags)};
    if (!request.h) {
        res.error = "WinHttpOpenRequest failed";
        return res;
    }

    std::wstring hdrs;
    for (const auto& [k, v] : req.headers) {
        hdrs += utf8_to_wide(k) + L": " + utf8_to_wide(v) + L"\r\n";
    }
    if (!hdrs.empty()) {
        WinHttpAddRequestHeaders(request.h, hdrs.c_str(), static_cast<DWORD>(hdrs.size()), WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE);
    }

    BOOL sent = WinHttpSendRequest(
        request.h,
        WINHTTP_NO_ADDITIONAL_HEADERS,
        0,
        req.body.empty() ? WINHTTP_NO_REQUEST_DATA : const_cast<char*>(req.body.data()),
        static_cast<DWORD>(req.body.size()),
        static_cast<DWORD>(req.body.size()),
        0
    );
    if (!sent || !WinHttpReceiveResponse(request.h, nullptr)) {
        res.error = "WinHttp request failed (err=" + std::to_string(GetLastError()) + ")";
        return res;
    }

    DWORD status = 0;
    DWORD status_sz = sizeof(status);
    if (WinHttpQueryHeaders(request.h, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_HEADER_NAME_BY_INDEX, &status, &status_sz, WINHTTP_NO_HEADER_INDEX)) {
        res.status_code = static_cast<int>(status);
    }

    DWORD avail = 0;
    while (WinHttpQueryDataAvailable(request.h, &avail) && avail > 0) {
        std::string chunk(avail, '\0');
        DWORD read = 0;
        if (!WinHttpReadData(request.h, chunk.data(), avail, &read) || read == 0) break;
        chunk.resize(read);
        res.body += chunk;
    }

    res.success = res.status_code >= 200 && res.status_code < 400;
    res.status_message = res.success ? "OK" : "HTTP " + std::to_string(res.status_code);
    return res;
}

std::string base64_encode(const std::string& input) {
    static constexpr char kTbl[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    std::string out;
    out.reserve(((input.size() + 2) / 3) * 4);
    uint32_t val = 0;
    int valb = -6;
    for (unsigned char c : input) {
        val = (val << 8) + c;
        valb += 8;
        while (valb >= 0) {
            out.push_back(kTbl[(val >> valb) & 0x3F]);
            valb -= 6;
        }
    }
    if (valb > -6) out.push_back(kTbl[((val << 8) >> (valb + 8)) & 0x3F]);
    while (out.size() % 4) out.push_back('=');
    return out;
}

bool base64_decode(const std::string& input, std::string& output) {
    int T[256];
    std::fill(std::begin(T), std::end(T), -1);
    static constexpr char kTbl[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for (int i = 0; i < 64; ++i) T[static_cast<unsigned char>(kTbl[i])] = i;
    output.clear();
    uint32_t val = 0;
    int valb = -8;
    for (unsigned char c : input) {
        if (std::isspace(c)) continue;
        if (c == '=') break;
        if (T[c] == -1) return false;
        val = (val << 6) + static_cast<uint32_t>(T[c]);
        valb += 6;
        if (valb >= 0) {
            output.push_back(static_cast<char>((val >> valb) & 0xFF));
            valb -= 8;
        }
    }
    return true;
}

bool crypt_hash(const std::string& algorithm, const std::string& data, std::string& out_hex, std::string& out_err) {
    std::string upper = algorithm;
    for (char& c : upper) c = static_cast<char>(std::toupper(static_cast<unsigned char>(c)));
    LPCWSTR alg_id = nullptr;
    if (upper == "SHA256" || upper == "SHA-256") alg_id = BCRYPT_SHA256_ALGORITHM;
    else if (upper == "SHA384" || upper == "SHA-384") alg_id = BCRYPT_SHA384_ALGORITHM;
    else if (upper == "SHA512" || upper == "SHA-512") alg_id = BCRYPT_SHA512_ALGORITHM;
    else if (upper == "SHA1" || upper == "SHA-1") alg_id = BCRYPT_SHA1_ALGORITHM;
    else if (upper == "MD5") alg_id = BCRYPT_MD5_ALGORITHM;
    else {
        out_err = "Unsupported hash algorithm: " + algorithm;
        return false;
    }

    BCRYPT_ALG_HANDLE hAlg = nullptr;
    if (BCryptOpenAlgorithmProvider(&hAlg, alg_id, nullptr, 0) < 0) {
        out_err = "BCryptOpenAlgorithmProvider failed.";
        return false;
    }
    DWORD hash_len = 0, cb_data = 0;
    BCryptGetProperty(hAlg, BCRYPT_HASH_LENGTH, reinterpret_cast<PUCHAR>(&hash_len), sizeof(hash_len), &cb_data, 0);
    std::vector<UCHAR> hash(hash_len);
    BCRYPT_HASH_HANDLE hHash = nullptr;
    bool ok = false;
    if (BCryptCreateHash(hAlg, &hHash, nullptr, 0, nullptr, 0, 0) >= 0) {
        if (BCryptHashData(hHash, reinterpret_cast<PUCHAR>(const_cast<char*>(data.data())), static_cast<ULONG>(data.size()), 0) >= 0 &&
            BCryptFinishHash(hHash, hash.data(), hash_len, 0) >= 0) {
            ok = true;
        }
        BCryptDestroyHash(hHash);
    }
    BCryptCloseAlgorithmProvider(hAlg, 0);
    if (!ok) {
        out_err = "BCrypt hashing failed.";
        return false;
    }
    out_hex.clear();
    out_hex.reserve(hash_len * 2);
    char hex[3];
    for (UCHAR b : hash) {
        std::snprintf(hex, sizeof(hex), "%02x", b);
        out_hex += hex;
    }
    return true;
}

bool crypt_random_bytes(size_t count, std::string& out_bytes) {
    out_bytes.resize(count);
    if (count == 0) return true;
    return BCryptGenRandom(nullptr, reinterpret_cast<PUCHAR>(out_bytes.data()), static_cast<ULONG>(count), BCRYPT_USE_SYSTEM_PREFERRED_RNG) >= 0;
}

bool set_clipboard(const std::string& text) {
    std::wstring w = utf8_to_wide(text);
    if (!OpenClipboard(nullptr)) return false;
    EmptyClipboard();
    HGLOBAL mem = GlobalAlloc(GMEM_MOVEABLE, (w.size() + 1) * sizeof(wchar_t));
    if (!mem) {
        CloseClipboard();
        return false;
    }
    void* ptr = GlobalLock(mem);
    if (ptr) {
        std::memcpy(ptr, w.c_str(), (w.size() + 1) * sizeof(wchar_t));
        GlobalUnlock(mem);
        SetClipboardData(CF_UNICODETEXT, mem);
    } else {
        GlobalFree(mem);
    }
    CloseClipboard();
    return ptr != nullptr;
}

void rconsole_create() {
    if (!GetConsoleWindow()) {
        AllocConsole();
        FILE* f = nullptr;
        freopen_s(&f, "CONOUT$", "w", stdout);
    }
}

void rconsole_print(const std::string& text) {
    rconsole_create();
    HANDLE h = GetStdHandle(STD_OUTPUT_HANDLE);
    if (h && h != INVALID_HANDLE_VALUE) {
        DWORD written = 0;
        WriteConsoleA(h, text.data(), static_cast<DWORD>(text.size()), &written, nullptr);
    }
}

void rconsole_clear() {
    HANDLE h = GetStdHandle(STD_OUTPUT_HANDLE);
    if (!h || h == INVALID_HANDLE_VALUE) return;
    CONSOLE_SCREEN_BUFFER_INFO csbi{};
    if (!GetConsoleScreenBufferInfo(h, &csbi)) return;
    DWORD cells = static_cast<DWORD>(csbi.dwSize.X) * static_cast<DWORD>(csbi.dwSize.Y);
    DWORD written = 0;
    COORD home{0, 0};
    FillConsoleOutputCharacterA(h, ' ', cells, home, &written);
    SetConsoleCursorPosition(h, home);
}

void rconsole_destroy() {
    if (GetConsoleWindow()) {
        FreeConsole();
    }
}

bool register_c_api_globals(uintptr_t /*L*/, const LuauCApiConfig& cfg) {
    // Gated until lua_pushcclosurek, lua_setfield, and lua_State::gt are verified for the target build.
    if (!cfg.rva_lua_pushcclosurek || !cfg.rva_lua_setfield || !cfg.off_lua_state_gt) {
        return false;
    }
    return false;
}

const std::string& luau_env_bootstrap() {
    static const std::string kBootstrap = R"LUAU(
do
  local env = getfenv(0)
  if not env.__cryp3d_env_init then
    env.__cryp3d_env_init = true

    local genv = {}
    env.getgenv = function() return genv end
    env.getrenv = function() return env end
    env.identifyexecutor = function() return "Cryp3d", "0.1.0" end
    env.getexecutorname = function() return "Cryp3d" end
    env.checkcaller = function() return true end

    env.islclosure = function(fn)
      return type(fn) == "function" and debug.info(fn, "s") ~= "[C]"
    end
    env.iscclosure = function(fn)
      return type(fn) == "function" and debug.info(fn, "s") == "[C]"
    end
    env.isexecutorclosure = function(fn)
      if type(fn) ~= "function" then return false end
      local src = debug.info(fn, "s")
      return src == "@cryp3d" or src == "[C]"
    end

    env.newcclosure = function(fn)
      assert(type(fn) == "function", "expected function")
      return coroutine.wrap(function(...)
        local args = { ... }
        while true do
          args = { coroutine.yield(fn(table.unpack(args))) }
        end
      end)
    end
    env.clonefunction = function(fn)
      assert(type(fn) == "function", "expected function")
      return function(...) return fn(...) end
    end

    local ro_tables = setmetatable({}, { __mode = "k" })
    env.setreadonly = function(t, state)
      assert(type(t) == "table", "expected table")
      ro_tables[t] = state and true or false
    end
    env.isreadonly = function(t)
      assert(type(t) == "table", "expected table")
      if ro_tables[t] ~= nil then return ro_tables[t] end
      return table.isfrozen and table.isfrozen(t) or false
    end
    env.getrawmetatable = function(obj) return getmetatable(obj) end
    env.setrawmetatable = function(obj, mt) return setmetatable(obj, mt) end

    local ref_map = setmetatable({}, { __mode = "k" })
    env.cloneref = function(inst)
      if typeof and typeof(inst) == "Instance" then
        ref_map[inst] = true
      end
      return inst
    end
    env.compareinstances = function(a, b) return a == b end

    env.gethui = function()
      local ok, core = pcall(function() return game:GetService("CoreGui") end)
      if ok and core then return core end
      local lp = game:GetService("Players").LocalPlayer
      return lp and lp:FindFirstChildOfClass("PlayerGui") or game
    end

    env.getinstances = function()
      local out = {}
      for _, v in ipairs(game:GetDescendants()) do
        out[#out + 1] = v
      end
      return out
    end
    env.getnilinstances = function() return {} end
    env.getloadedmodules = function()
      local out = {}
      for _, v in ipairs(game:GetDescendants()) do
        if v:IsA("ModuleScript") then out[#out + 1] = v end
      end
      return out
    end
    env.getrunningscripts = function()
      local out = {}
      for _, v in ipairs(game:GetDescendants()) do
        if v:IsA("LocalScript") or v:IsA("ModuleScript") then out[#out + 1] = v end
      end
      return out
    end
  end
end
)LUAU";
    return kBootstrap;
}

} // namespace cryp3d::internal::env
