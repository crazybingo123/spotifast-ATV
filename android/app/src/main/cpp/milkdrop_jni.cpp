#include <android/log.h>
#include <dlfcn.h>
#include <jni.h>
#include <projectM-4/projectM.h>

#include <atomic>
#include <chrono>
#include <cstdint>
#include <deque>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

#define LOG_TAG "SpotifastMilkDrop"
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, LOG_TAG, __VA_ARGS__)
#define LOGW(...) __android_log_print(ANDROID_LOG_WARN, LOG_TAG, __VA_ARGS__)
#define LOGE(...) __android_log_print(ANDROID_LOG_ERROR, LOG_TAG, __VA_ARGS__)

namespace {

using TapLatestCursorFn = uint64_t (*)();
using TapDefaultLagFn = uint32_t (*)();
using TapDrainStereoFn = uint32_t (*)(uint64_t* cursor, uint32_t lag_frames, float* out_interleaved, uint32_t max_frames);

struct TapApi {
    std::once_flag once;
    TapLatestCursorFn latest_cursor = nullptr;
    TapDefaultLagFn default_lag = nullptr;
    TapDrainStereoFn drain_stereo = nullptr;
};

TapApi g_tap;

void resolve_tap_api() {
    std::call_once(g_tap.once, []() {
        void* lib = dlopen("libspotifast_android.so", RTLD_NOLOAD | RTLD_LAZY);
        if (!lib) {
            lib = dlopen("libspotifast_android.so", RTLD_LAZY);
        }
        if (!lib) {
            LOGW("Could not dlopen libspotifast_android.so: %s", dlerror());
            return;
        }
        g_tap.latest_cursor = reinterpret_cast<TapLatestCursorFn>(dlsym(lib, "spotifast_tap_latest_cursor"));
        g_tap.default_lag = reinterpret_cast<TapDefaultLagFn>(dlsym(lib, "spotifast_tap_default_lag_frames"));
        g_tap.drain_stereo = reinterpret_cast<TapDrainStereoFn>(dlsym(lib, "spotifast_tap_drain_stereo"));
        LOGI("Resolved Rust AudioTap C-ABI: latest=%d lag=%d drain=%d",
             g_tap.latest_cursor != nullptr,
             g_tap.default_lag != nullptr,
             g_tap.drain_stereo != nullptr);
    });
}

enum class CmdType {
    LoadPreset,
    SetLocked,
    SetDuration,
    ResetCursor,
    SetLagFrames,
};

struct Command {
    CmdType type;
    std::string path;
    bool flag = false;
    double value = 0.0;
    uint32_t lag_frames = 0;
};

struct Instance {
    uint32_t generation = 0;
    std::atomic<bool> alive{false};
    projectm_handle pm = nullptr;

    std::mutex cmd_mutex;
    std::deque<Command> cmds;

    // GL-thread-only state
    uint64_t pcm_cursor = 0;
    uint32_t lag_frames = 8820; // ~200ms @ 44.1 kHz
    std::vector<float> pcm_scratch;
    std::string current_preset;
    std::chrono::steady_clock::time_point last_frame{};
    float slow_seconds = 0.0f;
    std::atomic<bool> failed_flag{false};
    std::atomic<bool> slow_flag{false};
    std::atomic<float> last_fps{60.0f};
};

std::mutex g_table_mutex;
std::vector<std::shared_ptr<Instance>> g_slots;
uint32_t g_next_generation = 1;

jlong pack_handle(uint32_t index, uint32_t generation) {
    return static_cast<jlong>((static_cast<uint64_t>(generation) << 32) | index);
}

std::shared_ptr<Instance> lookup_instance(jlong handle) {
    if (handle <= 0) {
        return nullptr;
    }
    uint32_t index = static_cast<uint32_t>(static_cast<uint64_t>(handle) & 0xFFFFFFFFu);
    uint32_t gen = static_cast<uint32_t>((static_cast<uint64_t>(handle) >> 32) & 0xFFFFFFFFu);
    std::lock_guard<std::mutex> lock(g_table_mutex);
    if (index >= g_slots.size()) {
        return nullptr;
    }
    auto inst = g_slots[index];
    if (!inst || !inst->alive.load(std::memory_order_acquire) || inst->generation != gen) {
        return nullptr;
    }
    return inst;
}

void on_preset_switch_failed(const char* preset_filename, const char* message, void* user_data) {
    auto* inst = static_cast<Instance*>(user_data);
    LOGW("Preset failed: %s (%s)", preset_filename ? preset_filename : "?", message ? message : "?");
    if (inst) {
        inst->failed_flag.store(true, std::memory_order_relaxed);
    }
}

void drain_commands(Instance* inst) {
    std::deque<Command> local;
    {
        std::lock_guard<std::mutex> lock(inst->cmd_mutex);
        local.swap(inst->cmds);
    }
    for (auto& cmd : local) {
        switch (cmd.type) {
            case CmdType::LoadPreset:
                inst->current_preset = cmd.path;
                inst->slow_seconds = 0.0f;
                inst->failed_flag.store(false, std::memory_order_relaxed);
                inst->slow_flag.store(false, std::memory_order_relaxed);
                if (!cmd.path.empty()) {
                    projectm_load_preset_file(inst->pm, cmd.path.c_str(), cmd.flag);
                }
                break;
            case CmdType::SetLocked:
                projectm_set_preset_locked(inst->pm, cmd.flag);
                break;
            case CmdType::SetDuration:
                projectm_set_preset_duration(inst->pm, cmd.value);
                break;
            case CmdType::ResetCursor:
                if (g_tap.latest_cursor) {
                    inst->pcm_cursor = g_tap.latest_cursor();
                }
                break;
            case CmdType::SetLagFrames:
                inst->lag_frames = cmd.lag_frames;
                break;
        }
    }
}

} // namespace

extern "C" {

JNIEXPORT jlong JNICALL
Java_rocks_spotifast_atv_milkdrop_MilkDropNative_nativeCreate(
    JNIEnv* /*env*/,
    jclass /*clazz*/,
    jint width,
    jint height,
    jint fps
) {
    resolve_tap_api();

    projectm_handle pm = projectm_create();
    if (!pm) {
        LOGE("projectm_create() failed");
        return 0;
    }

    int w = width > 0 ? width : 1920;
    int h = height > 0 ? height : 1080;
    int target_fps = fps > 0 ? fps : 60;

    projectm_set_window_size(pm, static_cast<size_t>(w), static_cast<size_t>(h));
    projectm_set_fps(pm, static_cast<uint32_t>(target_fps));
    projectm_set_mesh_size(pm, 48, 27);
    projectm_set_aspect_correction(pm, true);
    projectm_set_preset_duration(pm, 10.0);
    projectm_set_soft_cut_duration(pm, 2.7);
    projectm_set_hard_cut_enabled(pm, false);
    projectm_set_preset_locked(pm, false);

    auto inst = std::make_shared<Instance>();
    inst->pm = pm;
    inst->alive.store(true, std::memory_order_release);
    inst->pcm_scratch.resize(2048 * 2, 0.0f);
    inst->last_frame = std::chrono::steady_clock::now();
    if (g_tap.default_lag) {
        inst->lag_frames = g_tap.default_lag();
    }
    if (g_tap.latest_cursor) {
        inst->pcm_cursor = g_tap.latest_cursor();
    }
    projectm_set_preset_switch_failed_event_callback(pm, on_preset_switch_failed, inst.get());

    uint32_t index = 0;
    uint32_t gen = 0;
    {
        std::lock_guard<std::mutex> lock(g_table_mutex);
        gen = g_next_generation++;
        if (gen == 0) {
            gen = g_next_generation++;
        }
        inst->generation = gen;
        bool reused = false;
        for (size_t i = 0; i < g_slots.size(); ++i) {
            if (!g_slots[i]) {
                index = static_cast<uint32_t>(i);
                g_slots[i] = inst;
                reused = true;
                break;
            }
        }
        if (!reused) {
            index = static_cast<uint32_t>(g_slots.size());
            g_slots.push_back(inst);
        }
    }

    LOGI("Created projectM handle=%lld (%dx%d @ %d fps)",
         static_cast<long long>(pack_handle(index, gen)), w, h, target_fps);
    return pack_handle(index, gen);
}

JNIEXPORT void JNICALL
Java_rocks_spotifast_atv_milkdrop_MilkDropNative_nativeResize(
    JNIEnv* /*env*/,
    jclass /*clazz*/,
    jlong handle,
    jint width,
    jint height
) {
    auto inst = lookup_instance(handle);
    if (!inst || !inst->pm) return;
    if (width > 0 && height > 0) {
        projectm_set_window_size(inst->pm, static_cast<size_t>(width), static_cast<size_t>(height));
    }
}

JNIEXPORT jint JNICALL
Java_rocks_spotifast_atv_milkdrop_MilkDropNative_nativeRenderFrame(
    JNIEnv* /*env*/,
    jclass /*clazz*/,
    jlong handle
) {
    auto inst = lookup_instance(handle);
    if (!inst || !inst->pm) return 0;

    drain_commands(inst.get());

    if (g_tap.drain_stereo) {
        constexpr uint32_t kMaxFrames = 2048;
        uint32_t got = g_tap.drain_stereo(
            &inst->pcm_cursor,
            inst->lag_frames,
            inst->pcm_scratch.data(),
            kMaxFrames
        );
        if (got > 0) {
            projectm_pcm_add_float(inst->pm, inst->pcm_scratch.data(), got, PROJECTM_STEREO);
        }
    }

    projectm_opengl_render_frame(inst->pm);

    auto now = std::chrono::steady_clock::now();
    float dt = std::chrono::duration<float>(now - inst->last_frame).count();
    inst->last_frame = now;
    if (dt > 0.0001f && dt < 2.0f) {
        float fps = 1.0f / dt;
        float prev = inst->last_fps.load(std::memory_order_relaxed);
        inst->last_fps.store(prev * 0.85f + fps * 0.15f, std::memory_order_relaxed);

        // Watchdog: sustained < 25 fps for > 3 seconds flags the current preset.
        if (!inst->current_preset.empty() && fps < 25.0f) {
            inst->slow_seconds += dt;
            if (inst->slow_seconds > 3.0f) {
                inst->slow_flag.store(true, std::memory_order_relaxed);
            }
        } else {
            inst->slow_seconds = 0.0f;
        }
    }

    int status = 0;
    if (inst->failed_flag.exchange(false, std::memory_order_relaxed)) {
        status |= 1; // preset compile/load failed
    }
    if (inst->slow_flag.exchange(false, std::memory_order_relaxed)) {
        status |= 2; // preset sustained < 25 fps
    }
    return status;
}

JNIEXPORT jfloat JNICALL
Java_rocks_spotifast_atv_milkdrop_MilkDropNative_nativeGetFps(
    JNIEnv* /*env*/,
    jclass /*clazz*/,
    jlong handle
) {
    auto inst = lookup_instance(handle);
    return inst ? inst->last_fps.load(std::memory_order_relaxed) : 0.0f;
}

JNIEXPORT void JNICALL
Java_rocks_spotifast_atv_milkdrop_MilkDropNative_nativeLoadPreset(
    JNIEnv* env,
    jclass /*clazz*/,
    jlong handle,
    jstring path,
    jboolean smooth
) {
    auto inst = lookup_instance(handle);
    if (!inst || !path) return;
    const char* chars = env->GetStringUTFChars(path, nullptr);
    if (!chars) return;
    std::string p(chars);
    env->ReleaseStringUTFChars(path, chars);

    std::lock_guard<std::mutex> lock(inst->cmd_mutex);
    inst->cmds.push_back(Command{CmdType::LoadPreset, std::move(p), smooth == JNI_TRUE, 0.0, 0});
}

JNIEXPORT void JNICALL
Java_rocks_spotifast_atv_milkdrop_MilkDropNative_nativeSetLocked(
    JNIEnv* /*env*/,
    jclass /*clazz*/,
    jlong handle,
    jboolean locked
) {
    auto inst = lookup_instance(handle);
    if (!inst) return;
    std::lock_guard<std::mutex> lock(inst->cmd_mutex);
    inst->cmds.push_back(Command{CmdType::SetLocked, {}, locked == JNI_TRUE, 0.0, 0});
}

JNIEXPORT void JNICALL
Java_rocks_spotifast_atv_milkdrop_MilkDropNative_nativeSetPresetDuration(
    JNIEnv* /*env*/,
    jclass /*clazz*/,
    jlong handle,
    jdouble seconds
) {
    auto inst = lookup_instance(handle);
    if (!inst) return;
    std::lock_guard<std::mutex> lock(inst->cmd_mutex);
    inst->cmds.push_back(Command{CmdType::SetDuration, {}, false, seconds, 0});
}

JNIEXPORT void JNICALL
Java_rocks_spotifast_atv_milkdrop_MilkDropNative_nativeResetCursor(
    JNIEnv* /*env*/,
    jclass /*clazz*/,
    jlong handle
) {
    auto inst = lookup_instance(handle);
    if (!inst) return;
    std::lock_guard<std::mutex> lock(inst->cmd_mutex);
    inst->cmds.push_back(Command{CmdType::ResetCursor, {}, false, 0.0, 0});
}

JNIEXPORT void JNICALL
Java_rocks_spotifast_atv_milkdrop_MilkDropNative_nativeSetLagFrames(
    JNIEnv* /*env*/,
    jclass /*clazz*/,
    jlong handle,
    jint lag_frames
) {
    auto inst = lookup_instance(handle);
    if (!inst) return;
    uint32_t clamped = lag_frames > 0 ? static_cast<uint32_t>(lag_frames) : 0u;
    std::lock_guard<std::mutex> lock(inst->cmd_mutex);
    inst->cmds.push_back(Command{CmdType::SetLagFrames, {}, false, 0.0, clamped});
}

JNIEXPORT void JNICALL
Java_rocks_spotifast_atv_milkdrop_MilkDropNative_nativeDestroy(
    JNIEnv* /*env*/,
    jclass /*clazz*/,
    jlong handle
) {
    std::shared_ptr<Instance> inst;
    {
        std::lock_guard<std::mutex> lock(g_table_mutex);
        if (handle <= 0) return;
        uint32_t index = static_cast<uint32_t>(static_cast<uint64_t>(handle) & 0xFFFFFFFFu);
        uint32_t gen = static_cast<uint32_t>((static_cast<uint64_t>(handle) >> 32) & 0xFFFFFFFFu);
        if (index >= g_slots.size()) return;
        auto candidate = g_slots[index];
        if (!candidate || !candidate->alive.load(std::memory_order_acquire) || candidate->generation != gen) return;
        candidate->alive.store(false, std::memory_order_release);
        g_slots[index].reset();
        inst = std::move(candidate);
    }

    if (inst->pm) {
        projectm_destroy(inst->pm);
        inst->pm = nullptr;
    }
    LOGI("Destroyed projectM handle=%lld", static_cast<long long>(handle));
}

} // extern "C"
