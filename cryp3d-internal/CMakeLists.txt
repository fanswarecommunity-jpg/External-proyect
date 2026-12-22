cmake_minimum_required(VERSION 3.20)
project(cryp3d_internal LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

add_library(cryp3d_internal SHARED
    src/dllmain.cpp
    src/executor.cpp
)

target_include_directories(cryp3d_internal PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/include
    ${CMAKE_CURRENT_SOURCE_DIR}/src
)

target_compile_definitions(cryp3d_internal PRIVATE
    WIN32_LEAN_AND_MEAN
    NOMINMAX
    _CRT_SECURE_NO_WARNINGS
)

# Optional: pass -DCRYP3D_LUAU_DIR=<path-to-luau> to compile Luau source to bytecode in-process.
set(CRYP3D_LUAU_DIR "" CACHE PATH "Path to Luau source/build directory (optional)")
if(CRYP3D_LUAU_DIR AND EXISTS "${CRYP3D_LUAU_DIR}/Compiler/include")
    target_include_directories(cryp3d_internal PRIVATE
        "${CRYP3D_LUAU_DIR}/Compiler/include"
        "${CRYP3D_LUAU_DIR}/Common/include"
    )
    target_compile_definitions(cryp3d_internal PRIVATE CRYP3D_HAS_LUAU_COMPILER=1)
    if(TARGET Luau.Compiler)
        target_link_libraries(cryp3d_internal PRIVATE Luau.Compiler)
    endif()
endif()
