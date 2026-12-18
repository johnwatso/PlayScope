// Lab-only ADLX adapter. No CLI, IPC or DLL export. Excluded from installed helpers.
// An eventual host must supply an identity-pinned, exclusive local session and
// durable snapshot store. No such host is enabled for any real board/driver.
#ifdef PLAYSCOPE_EXPERIMENTAL_ADLX
#include <string.h>
enum class Outcome { Rejected, Verified, Restored, ReviewRequired };
struct LocalTrial {
    // Check GPU identity, driver, full snapshot, rendering, health and live local consent.
    virtual bool ready(IADLXGPU*, const char* expected, int proposed) = 0;
    virtual bool persist(const char* before, const char* expected) = 0;
    virtual bool record(const char* observed, Outcome result) = 0;
};
static Outcome experimentalPowerReduction(IADLXSystem* system, LocalTrial& session, int proposed) {
    Ref<IADLXGPUList> gpus;
    // Fail closed even for a second integrated adapter in this initial prototype.
    if (!ADLX_SUCCEEDED(system->GetGPUs(&gpus.p)) || gpus->Size()!=1) return Outcome::Rejected;
    Ref<IADLXGPU> gpu;
    Ref<IADLXGPUTuningServices> service;
    Ref<IADLXInterface> base;
    Ref<IADLXManualPowerTuning1> power;
    ADLX_GPU_TYPE kind=GPUTYPE_UNDEFINED;
    adlx_bool supported=false;
    if (!ADLX_SUCCEEDED(gpus->At(gpus->Begin(),&gpu.p)) || !ADLX_SUCCEEDED(gpu->Type(&kind)) || kind!=GPUTYPE_DISCRETE ||
        !ADLX_SUCCEEDED(system->GetGPUTuningServices(&service.p)) ||
        !ADLX_SUCCEEDED(service->IsSupportedManualPowerTuning(gpu.p,&supported)) || !supported ||
        !ADLX_SUCCEEDED(service->GetManualPowerTuning(gpu.p,&base.p)) ||
        !ADLX_SUCCEEDED(base->QueryInterface(IADLXManualPowerTuning1::IID(),(void**)&power.p))) return Outcome::Rejected;
    adlx_int current=0, def=0;
    ADLX_IntRange range{};
    if (!ADLX_SUCCEEDED(power->GetPowerLimitRange(&range)) || range.step<=0 ||
        !ADLX_SUCCEEDED(power->GetPowerLimit(&current)) || !ADLX_SUCCEEDED(power->GetPowerLimitDefault(&def)) ||
        current>def || current>range.maxValue || proposed<range.minValue ||
        (long long)current-proposed!=range.step || ((long long)proposed-range.minValue)%range.step) return Outcome::Rejected;
    char before[8192]={}, expected[8192]={}, observed[8192]={};
    Output original(before,sizeof before);
    snapshot(system,original);
    // Never switch modes or reset a preset, automatic or factory profile.
    if (!strstr(before,"\ttuning_factory=false") || !strstr(before,"\ttuning_auto_uv=false") ||
        !strstr(before,"\ttuning_auto_oc=false") || !strstr(before,"\ttuning_auto_vram_oc=false") ||
        strstr(before,"\ttuning_preset=") || original.len>=sizeof before-1) return Outcome::Rejected;
    const char* field=strstr(before,"\ttuning_power_limit_pct=");
    const char* tail=field?strchr(field+1,'\t'):nullptr;
    if (!tail) return Outcome::Rejected;
    int n=snprintf(expected,sizeof expected,"%.*s\ttuning_power_limit_pct=%d%s",(int)(field-before),before,proposed,tail);
    if (n<=0 || n>=(int)sizeof expected || !session.ready(gpu.p,before,proposed) ||
        !session.persist(before,expected) || !session.ready(gpu.p,before,proposed)) return Outcome::Rejected;
    auto verify=[&](const char* wanted){
        for (int i=0;i<6;i++){
            Sleep(100);
            Output probe(observed,sizeof observed);
            observed[0]=0;
            snapshot(system,probe);
            if (strcmp(wanted,observed)==0) return true;
        }
        return false;
    };
    ADLX_RESULT applied=power->SetPowerLimit(proposed);
    bool verified=verify(expected);
    if (ADLX_SUCCEEDED(applied) && verified && session.record(observed,Outcome::Verified)) return Outcome::Verified;
    // Never loop fighting other tuning utilities. Only undo our exact edit, or
    // confirm the original. Any other change requires local review.
    if (strcmp(observed,before)==0 || (verified && session.ready(gpu.p,expected,current) &&
        ADLX_SUCCEEDED(power->SetPowerLimit(current)) && verify(before))) {
        if (session.record(observed,Outcome::Restored)) return Outcome::Restored;
    }
    session.record(observed,Outcome::ReviewRequired);
    return Outcome::ReviewRequired;
}
#endif
