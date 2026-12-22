#include "executor.hpp"
#include <Windows.h>

BOOL APIENTRY DllMain(HMODULE hModule, DWORD reason, LPVOID /*reserved*/) {
    switch (reason) {
    case DLL_PROCESS_ATTACH:
        DisableThreadLibraryCalls(hModule);
        cryp3d::internal::start_pipe_server();
        break;
    case DLL_PROCESS_DETACH:
        cryp3d::internal::stop_pipe_server();
        break;
    default:
        break;
    }
    return TRUE;
}
