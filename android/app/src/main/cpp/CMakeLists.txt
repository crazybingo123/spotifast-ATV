cmake_minimum_required(VERSION 3.22.1)
project(spotifast_milkdrop LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

include(FetchContent)

# Pin official libprojectM 4.1.8 self-contained release archive (includes vendored
# projectM-eval and glm; no libprojectM source copied into this repository).
set(ENABLE_GLES ON CACHE BOOL "" FORCE)
set(ENABLE_CXX_INTERFACE OFF CACHE BOOL "" FORCE)
set(ENABLE_PLAYLIST OFF CACHE BOOL "" FORCE)
set(ENABLE_SYSTEM_GLM OFF CACHE BOOL "" FORCE)
set(ENABLE_SYSTEM_PROJECTM_EVAL OFF CACHE BOOL "" FORCE)
set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(BUILD_TESTING OFF CACHE BOOL "" FORCE)
set(ENABLE_TESTING OFF CACHE BOOL "" FORCE)
set(BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(ENABLE_DEBUG_POSTFIX OFF CACHE BOOL "" FORCE)
set(ENABLE_INSTALL OFF CACHE BOOL "" FORCE)

FetchContent_Declare(
    libprojectM
    URL https://github.com/projectM-visualizer/projectm/releases/download/v4.1.8/libprojectM-4.1.8.tar.gz
    URL_HASH SHA256=f72135e8b8e5fd807f908537255b41ac7ba4830309265e830cb756535487239e
)
FetchContent_MakeAvailable(libprojectM)

add_library(spotifast_milkdrop SHARED
    milkdrop_jni.cpp
)

target_link_libraries(spotifast_milkdrop
    PRIVATE
        libprojectM::projectM
        GLESv3
        EGL
        android
        log
        dl
)

target_link_options(spotifast_milkdrop
    PRIVATE
        "-Wl,-z,max-page-size=16384"
)
