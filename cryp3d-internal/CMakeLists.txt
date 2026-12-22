cmake_minimum_required(VERSION 3.20)
project(cryp3d_internal LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

add_library(cryp3d_internal SHARED
    src/dllmain.cpp
    src/executor.cpp
    src/env.cpp
)

set_property(TARGET cryp3d_internal PROPERTY
    MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>"
)

target_include_directories(cryp3d_internal PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/include
    ${CMAKE_CURRENT_SOURCE_DIR}/src
)

target_link_libraries(cryp3d_internal PRIVATE
    winhttp
    bcrypt
)

target_compile_definitions(cryp3d_internal PRIVATE
    WIN32_LEAN_AND_MEAN
    NOMINMAX
    _CRT_SECURE_NO_WARNINGS
)

# Optional: pass -DCRYP3D_LUAU_DIR=<path-to-luau> to use a local Luau checkout,
# or leave CRYP3D_FETCH_LUAU=ON to fetch Luau automatically via FetchContent.
set(CRYP3D_LUAU_DIR "" CACHE PATH "Path to Luau source/build directory (optional)")
option(CRYP3D_FETCH_LUAU "Fetch Luau via FetchContent when CRYP3D_LUAU_DIR is not set" ON)

if(CRYP3D_LUAU_DIR AND EXISTS "${CRYP3D_LUAU_DIR}/Compiler/include")
    target_include_directories(cryp3d_internal PRIVATE
        "${CRYP3D_LUAU_DIR}/Compiler/include"
        "${CRYP3D_LUAU_DIR}/Common/include"
    )
    target_compile_definitions(cryp3d_internal PRIVATE CRYP3D_HAS_LUAU_COMPILER=1)
    if(TARGET Luau.Compiler)
        target_link_libraries(cryp3d_internal PRIVATE Luau.Compiler)
    endif()
elseif(CRYP3D_FETCH_LUAU)
    set(CMAKE_POLICY_VERSION_MINIMUM "3.5" CACHE STRING "" FORCE)
    include(FetchContent)
    set(LUAU_BUILD_CLI OFF CACHE BOOL "" FORCE)
    set(LUAU_BUILD_TESTS OFF CACHE BOOL "" FORCE)
    set(LUAU_BUILD_WEB OFF CACHE BOOL "" FORCE)
    set(LUAU_EXTERN_C OFF CACHE BOOL "" FORCE)
    FetchContent_Declare(
        luau
        GIT_REPOSITORY https://github.com/luau-lang/luau.git
        GIT_TAG 0.654
        GIT_SHALLOW TRUE
    )
    FetchContent_MakeAvailable(luau)
    target_compile_definitions(cryp3d_internal PRIVATE CRYP3D_HAS_LUAU_COMPILER=1)
    target_link_libraries(cryp3d_internal PRIVATE Luau.Compiler)
endif()
