#pragma once

#include <cstdint>
#include <string>

namespace cryp3d::internal {

struct ExecutorConfig {
    uint8_t identity = 8;
    bool auto_exec = false;
};

// Starts the named-pipe server (\\.\pipe\Cryp3dExecutor) on a background worker thread.
void start_pipe_server();

// Stops the pipe server and signals the worker thread to exit cleanly.
void stop_pipe_server();

} // namespace cryp3d::internal
