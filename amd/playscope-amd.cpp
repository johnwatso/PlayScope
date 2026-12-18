// Reads AMD GPU tuning settings and each display's FreeSync settings, and prints them. Changes nothing.
// Output: one "info\t..." line (tuning), one "displays\tstatus=ok|unavailable" line, then one "display\t..." line per
// AMD display (at most 8). A value is left out when ADLX doesn't answer: PlayScope treats missing as unknown.
// PlayScope runs this at match start if it is installed. It is a separate program because AMD's SDK has its own terms:
// see EULA.txt. This source file is PlayScope's own; scripts/build-amd.sh fetches AMD's headers.
#include <windows.h>
#include <stdio.h>
#include <stdarg.h>
#include "ADLX.h"
#include "IDisplays.h"
#include "IDisplaySettings.h"
#include "IGPUTuning.h"
#include "IGPUAutoTuning.h"
#include "IGPUManualFanTuning.h"
#include "IGPUManualGFXTuning.h"
#include "IGPUManualPowerTuning.h"
#include "IGPUManualVRAMTuning.h"
#include "IGPUPresetTuning.h"
using namespace adlx;

template<class T> struct Ref {
    T* p = nullptr;
    ~Ref() { if (p) p->Release(); }
    T* operator->() { return p; }
};
struct Output {
    char* buf; size_t cap, len = 0;
    Output(char* buffer, size_t capacity) : buf(buffer), cap(capacity) {}
    void add(const char* fmt, ...) {
        if (len >= cap) return;
        va_list args; va_start(args, fmt);
        int n = vsnprintf(buf + len, cap - len, fmt, args); va_end(args);
        if (n > 0) len += (size_t)n < cap - len ? (size_t)n : cap - len - 1;
    }
    void number(const char* key, ADLX_RESULT result, adlx_int value) {
        if (ADLX_SUCCEEDED(result)) add("\t%s=%d", key, value);
    }
    void range(const char* key, ADLX_RESULT result, const ADLX_IntRange& v) {
        if (ADLX_SUCCEEDED(result) && v.step > 0 && v.maxValue >= v.minValue)
            add("\trange_%s=%d:%d:%d", key, v.minValue, v.maxValue, v.step);
    }
    void flag(const char* key, ADLX_RESULT result, adlx_bool value) {
        if (ADLX_SUCCEEDED(result)) add("\t%s=%s", key, value ? "true" : "false");
    }
    // Printable text only, without tabs or line breaks, at most 64 characters.
    void text(const char* key, const char* value) {
        if (!value) return;
        add("\t%s=", key);
        int n = 0;
        for (const unsigned char* c = (const unsigned char*)value; *c && n < 64; ++c, ++n) add("%c", *c < 32 || *c == 127 ? ' ' : *c);
    }
};

// FreeSync supported and enabled for every display on an AMD GPU, with what PlayScope needs to tell which monitor
// each one is: its EDID name and native resolution.
static bool displays(IADLXSystem* system, Output& out) {
    Ref<IADLXDisplayServices> services;
    Ref<IADLXDisplayList> list;
    if (!ADLX_SUCCEEDED(system->GetDisplaysServices(&services.p)) || !ADLX_SUCCEEDED(services->GetDisplays(&list.p))) return false;
    out.add("\ndisplays\tstatus=ok\tcount=%u", list->Size());
    unsigned n = 0;
    for (adlx_uint i = list->Begin(); i < list->End() && n < 8; ++i) {
        Ref<IADLXDisplay> display;
        if (!ADLX_SUCCEEDED(list->At(i, &display.p))) continue;
        out.add("\ndisplay\tindex=%u", n++);
        const char* name = nullptr;
        if (ADLX_SUCCEEDED(display->Name(&name))) out.text("name", name);
        adlx_int w = 0, h = 0;
        if (ADLX_SUCCEEDED(display->NativeResolution(&w, &h)) && w > 0 && h > 0) out.add("\tnative_width=%d\tnative_height=%d", w, h);
        adlx_double hz = 0;
        if (ADLX_SUCCEEDED(display->RefreshRate(&hz)) && hz > 0) out.add("\trefresh_hz=%.3f", hz);
        Ref<IADLXDisplayFreeSync> freesync;
        if (ADLX_SUCCEEDED(services->GetFreeSync(display.p, &freesync.p))) {
            adlx_bool b = false; ADLX_RESULT r;
            r = freesync->IsSupported(&b); out.flag("freesync_supported", r, b);
            r = freesync->IsEnabled(&b); out.flag("freesync_enabled", r, b);
        }
    }
    return true;
}

static void snapshot(IADLXSystem* system, Output& out) {
    Ref<IADLXGPUList> list;
    if (!ADLX_SUCCEEDED(system->GetGPUs(&list.p))) return;
    Ref<IADLXGPU> selected;
    unsigned count = 0;
    for (adlx_uint i = list->Begin(); i < list->End(); ++i) {
        Ref<IADLXGPU> gpu;
        ADLX_GPU_TYPE type = GPUTYPE_UNDEFINED;
        if (ADLX_SUCCEEDED(list->At(i, &gpu.p)) && ADLX_SUCCEEDED(gpu->Type(&type)) && type == GPUTYPE_DISCRETE) {
            ++count;
            if (!selected.p) { selected.p = gpu.p; gpu.p = nullptr; }
        }
    }
    // Never silently choose among several AMD discrete adapters.
    if (count != 1) { out.add("\ttuning_status=%s", count ? "multiple AMD GPUs" : "no AMD discrete GPU"); return; }
    Ref<IADLXGPUTuningServices> tuning;
    if (!ADLX_SUCCEEDED(system->GetGPUTuningServices(&tuning.p))) return;
    const char* name = nullptr;
    if (ADLX_SUCCEEDED(selected->Name(&name)) && name) {
        out.add("\ttuning_gpu=");
        for (const unsigned char* c = (const unsigned char*)name; *c; ++c) out.add("%c", *c < 32 ? ' ' : *c);
    }
    out.add("\ttuning_status=available");
    adlx_bool b = false; ADLX_RESULT r;
    const char* id = nullptr;
    if (ADLX_SUCCEEDED(selected->DeviceId(&id))) out.text("tuning_device_id", id);
    if (ADLX_SUCCEEDED(selected->SubSystemId(&id))) out.text("tuning_subsystem_id", id);
    {
        Ref<IADLXInterface> base;
        Ref<IADLXManualFanTuning> fan;
        if (ADLX_SUCCEEDED(tuning->GetManualFanTuning(selected.p, &base.p)) &&
            ADLX_SUCCEEDED(base->QueryInterface(IADLXManualFanTuning::IID(), (void**)&fan.p))) {
            adlx_int v = 0;
            r = fan->GetZeroRPMState(&b); out.flag("tuning_zero_rpm", r, b);
            { ADLX_IntRange limits{}; r = fan->GetMinFanSpeedRange(&limits); out.range("min_fan", r, limits); }
            r = fan->GetMinFanSpeed(&v); out.number("tuning_min_fan", r, v);
            { ADLX_IntRange limits{}; r = fan->GetTargetFanSpeedRange(&limits); out.range("target_fan", r, limits); }
            r = fan->GetTargetFanSpeed(&v); out.number("tuning_target_fan", r, v);
            { ADLX_IntRange limits{}; r = fan->GetMinAcousticLimitRange(&limits); out.range("acoustic_limit", r, limits); }
            r = fan->GetMinAcousticLimit(&v); out.number("tuning_acoustic_limit", r, v);
            Ref<IADLXManualFanTuningStateList> states;
            if (ADLX_SUCCEEDED(fan->GetFanTuningStates(&states.p)) && states->Size() <= 16) {
                char buf[512] = {};
                Output curve{buf, sizeof buf};
                for (adlx_uint i = states->Begin(); i < states->End(); ++i) {
                    Ref<IADLXManualFanTuningState> state;
                    adlx_int temp, speed;
                    if (!ADLX_SUCCEEDED(states->At(i, &state.p)) || !ADLX_SUCCEEDED(state->GetTemperature(&temp))
                        || !ADLX_SUCCEEDED(state->GetFanSpeed(&speed))) { curve.len = 0; break; }
                    curve.add("%s%d:%d", curve.len ? "|" : "", temp, speed);
                }
                if (curve.len) out.add("\ttuning_fan_curve=%s", buf);
            }
        }
    }
    r = tuning->IsAtFactory(selected.p, &b); out.flag("tuning_factory", r, b);
    {
        Ref<IADLXInterface> base;
        Ref<IADLXGPUAutoTuning> automatic;
        if (ADLX_SUCCEEDED(tuning->GetAutoTuning(selected.p, &base.p)) &&
            ADLX_SUCCEEDED(base->QueryInterface(IADLXGPUAutoTuning::IID(), (void**)&automatic.p))) {
            r = automatic->IsCurrentUndervoltGPU(&b); out.flag("tuning_auto_uv", r, b);
            r = automatic->IsCurrentOverclockGPU(&b); out.flag("tuning_auto_oc", r, b);
            r = automatic->IsCurrentOverclockVRAM(&b); out.flag("tuning_auto_vram_oc", r, b);
        }
    }
    {
        Ref<IADLXInterface> base;
        Ref<IADLXManualGraphicsTuning2> gfx;
        Ref<IADLXManualGraphicsTuning2_1> defaults;
        if (ADLX_SUCCEEDED(tuning->GetManualGFXTuning(selected.p, &base.p)) &&
            ADLX_SUCCEEDED(base->QueryInterface(IADLXManualGraphicsTuning2::IID(), (void**)&gfx.p))) {
            adlx_int v = 0;
            { ADLX_IntRange limits{}; r = gfx->GetGPUVoltageRange(&limits); out.range("voltage_mv", r, limits); }
            r = gfx->GetGPUVoltage(&v); out.number("tuning_voltage_mv", r, v);
            { ADLX_IntRange limits{}; r = gfx->GetGPUMaxFrequencyRange(&limits); out.range("max_frequency_mhz", r, limits); }
            r = gfx->GetGPUMaxFrequency(&v); out.number("tuning_max_frequency_mhz", r, v);
            { ADLX_IntRange limits{}; r = gfx->GetGPUMinFrequencyRange(&limits); out.range("min_frequency_mhz", r, limits); }
            r = gfx->GetGPUMinFrequency(&v); out.number("tuning_min_frequency_mhz", r, v);
            if (ADLX_SUCCEEDED(base->QueryInterface(IADLXManualGraphicsTuning2_1::IID(), (void**)&defaults.p))) {
                r = defaults->GetGPUMinFrequencyDefault(&v); out.number("tuning_default_min_frequency_mhz", r, v);
                r = defaults->GetGPUVoltageDefault(&v); out.number("tuning_default_voltage_mv", r, v);
                r = defaults->GetGPUMaxFrequencyDefault(&v); out.number("tuning_default_max_frequency_mhz", r, v);
            }
        }
    }
    {
        Ref<IADLXInterface> base;
        Ref<IADLXManualVRAMTuning2> vram;
        Ref<IADLXManualVRAMTuning2_1> defaults;
        if (ADLX_SUCCEEDED(tuning->GetManualVRAMTuning(selected.p, &base.p)) &&
            ADLX_SUCCEEDED(base->QueryInterface(IADLXManualVRAMTuning2::IID(), (void**)&vram.p))) {
            adlx_int v = 0;
            { ADLX_IntRange limits{}; r = vram->GetMaxVRAMFrequencyRange(&limits); out.range("vram_max_mhz", r, limits); }
            r = vram->GetMaxVRAMFrequency(&v); out.number("tuning_vram_max_mhz", r, v);
            static const char* const timings[] = {"default", "fast", "fast level 2", "automatic", "level 1", "level 2"};
            ADLX_MEMORYTIMING_DESCRIPTION timing = MEMORYTIMING_DEFAULT;
            if (ADLX_SUCCEEDED(vram->GetMemoryTimingDescription(&timing)) && (unsigned)timing < sizeof timings / sizeof *timings)
                out.add("\ttuning_memory_timing=%s", timings[timing]);
            if (ADLX_SUCCEEDED(base->QueryInterface(IADLXManualVRAMTuning2_1::IID(), (void**)&defaults.p))) {
                r = defaults->GetMaxVRAMFrequencyDefault(&v); out.number("tuning_default_vram_max_mhz", r, v);
            }
        }
    }
    {
        Ref<IADLXInterface> base;
        Ref<IADLXManualPowerTuning> power;
        Ref<IADLXManualPowerTuning1> defaults;
        if (ADLX_SUCCEEDED(tuning->GetManualPowerTuning(selected.p, &base.p)) &&
            ADLX_SUCCEEDED(base->QueryInterface(IADLXManualPowerTuning::IID(), (void**)&power.p))) {
            adlx_int v = 0;
            { ADLX_IntRange limits{}; r = power->GetPowerLimitRange(&limits); out.range("power_limit_pct", r, limits); }
            r = power->GetPowerLimit(&v); out.number("tuning_power_limit_pct", r, v);
            if (ADLX_SUCCEEDED(base->QueryInterface(IADLXManualPowerTuning1::IID(), (void**)&defaults.p))) {
                r = defaults->GetPowerLimitDefault(&v); out.number("tuning_default_power_limit_pct", r, v);
            }
        }
    }
    {
        Ref<IADLXInterface> base;
        Ref<IADLXGPUPresetTuning> preset;
        if (ADLX_SUCCEEDED(tuning->GetPresetTuning(selected.p, &base.p)) &&
            ADLX_SUCCEEDED(base->QueryInterface(IADLXGPUPresetTuning::IID(), (void**)&preset.p))) {
            if (ADLX_SUCCEEDED(preset->IsCurrentRage(&b)) && b) out.add("\ttuning_preset=rage");
            else if (ADLX_SUCCEEDED(preset->IsCurrentTurbo(&b)) && b) out.add("\ttuning_preset=turbo");
            else if (ADLX_SUCCEEDED(preset->IsCurrentPowerSaver(&b)) && b) out.add("\ttuning_preset=power saver");
            else if (ADLX_SUCCEEDED(preset->IsCurrentQuiet(&b)) && b) out.add("\ttuning_preset=quiet");
            else if (ADLX_SUCCEEDED(preset->IsCurrentBalanced(&b)) && b) out.add("\ttuning_preset=balanced");
        }
    }
}

#include "experimental-power.h"

static void read(Output& out) {
    out.add("info\ttuning_status=AMD ADLX unavailable");
    bool listed = false;
    // Use only the installed system driver, never DLLs beside the app or in the working directory.
    HMODULE dll = LoadLibraryExW(ADLX_DLL_NAMEW, nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!dll) { out.add("\ndisplays\tstatus=unavailable"); return; }
    auto init = (ADLXInitialize_Fn)GetProcAddress(dll, ADLX_INIT_FUNCTION_NAME);
    auto terminate = (ADLXTerminate_Fn)GetProcAddress(dll, ADLX_TERMINATE_FUNCTION_NAME);
    IADLXSystem* system = nullptr;
    if (init && terminate && ADLX_SUCCEEDED(init(ADLX_FULL_VERSION, &system))) {
        // Tuning first: its "info" line must stay one line.
        snapshot(system, out); // Ref objects release before ADLXTerminate.
        listed = displays(system, out);
        terminate();
    }
    FreeLibrary(dll);
    if (!listed) out.add("\ndisplays\tstatus=unavailable");
}

int main() {
    static char buf[8192];
    Output out{buf, sizeof buf};
    read(out);
    puts(buf);
    fflush(stdout); // AMD's driver can end the process before the usual flush at exit, which lost about 1 in 5 answers
}
