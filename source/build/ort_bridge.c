// Echo_DUB. GPL-3.0. Small, synchronous binding for the official ONNX Runtime C API.
// One runtime per worker. Session calls run serially. Tensors are numeric CPU buffers.
#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#include <windows.h>
#include <dxgi.h>
#ifndef _Frees_ptr_opt_
#define _Frees_ptr_opt_
#endif
#define PUBLIC __declspec(dllexport)
#else
#define PUBLIC __attribute__((visibility("default")))
#endif
#include <stdio.h>
#include "onnxruntime_c_api.h"

typedef OrtStatus *(ORT_API_CALL *AppendDml)(OrtSessionOptions*,int);
typedef struct {
    void *data;
    size_t count;
    int kind, rank;
    int64_t shape[16];
    OrtValue *owner;
} Tensor;

static const OrtApi *api;
static OrtEnv *env;
static OrtMemoryInfo *memory;
static OrtAllocator *allocator;
static AppendDml add_dml;
static char error_msg[1536];

PUBLIC const char *echo_error(void) { return error_msg; }
static int err(const char *s) {
    snprintf(error_msg,sizeof(error_msg),"%s",s ? s : "Unknown error");
    return -1;
}
static int problem(OrtStatus *status) {
    if (!status) return 0;
    err(api->GetErrorMessage(status));
    api->ReleaseStatus(status);
    return 1;
}
#define TRY(call) do { if(problem(api->call)) goto fail; } while(0)
PUBLIC int echo_init(const OrtApiBase *base, AppendDml append) {
    if (env) return 0;
    if (!base || !(api=base->GetApi(ORT_API_VERSION))) return err("ONNX Runtime API version mismatch");
    add_dml=append;
    TRY(CreateEnv(ORT_LOGGING_LEVEL_ERROR,"Echo_DUB",&env));
    TRY(DisableTelemetryEvents(env));
    TRY(CreateCpuMemoryInfo(OrtArenaAllocator,OrtMemTypeDefault,&memory));
    TRY(GetAllocatorWithDefaultOptions(&allocator));
    return 0;
fail:
    if(memory) api->ReleaseMemoryInfo(memory);
    if(env) api->ReleaseEnv(env);
    memory=NULL; env=NULL;
    return -1;
}
PUBLIC int echo_adapter(unsigned index, char *name, int capacity, unsigned *vendor, uint64_t *vram) {
#ifdef _WIN32
    static const GUID iid={0x770AAE78,0xF26F,0x4DBA,{0xA8,0x29,0x25,0x3C,0x83,0xD1,0xB3,0x87}};
    IDXGIFactory1 *factory=NULL;
    IDXGIAdapter1 *adapter=NULL;
    DXGI_ADAPTER_DESC1 desc;
    if (FAILED(CreateDXGIFactory1(&iid,(void**)&factory))) return 0;
    HRESULT hr=IDXGIFactory1_EnumAdapters1(factory,index,&adapter);
    IDXGIFactory1_Release(factory);
    if(FAILED(hr)) return 0;
    hr=IDXGIAdapter1_GetDesc1(adapter,&desc);
    IDXGIAdapter1_Release(adapter);
    if(FAILED(hr) || (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE)) return -1;
    if (!WideCharToMultiByte(CP_UTF8,0,desc.Description,-1,name,capacity,NULL,NULL)) return -1;
    *vendor=desc.VendorId;
    *vram=(uint64_t)desc.DedicatedVideoMemory;
    return 1;
#else
    (void)index; (void)name; (void)capacity; (void)vendor; (void)vram;
    return 0;
#endif
}
PUBLIC int echo_open(const ORTCHAR_T *path, int threads, int adapter, OrtSession **out) {
    OrtSessionOptions *opt=NULL;
    *out=NULL;
    if(!env) return err("Initialize the engine first");
    TRY(CreateSessionOptions(&opt));
    TRY(SetIntraOpNumThreads(opt,threads));
    TRY(SetInterOpNumThreads(opt,1));
    TRY(SetSessionExecutionMode(opt,ORT_SEQUENTIAL));
    TRY(AddSessionConfigEntry(opt,"session.intra_op.allow_spinning","0"));
    // CPU sessions share large external weights. Avoid extra packed copies and
    // persistent arenas per graph. Keep provider-specific optimizations for DML.
    if (adapter<0) {
        TRY(AddSessionConfigEntry(opt,"session.disable_prepacking","1"));
        TRY(DisableCpuMemArena(opt));
        TRY(DisableMemPattern(opt));
    }
    TRY(SetSessionGraphOptimizationLevel(opt,ORT_ENABLE_ALL));
    if (adapter>=0) {
        TRY(DisableMemPattern(opt));
        if (!add_dml) {err("DirectML provider is unavailable");goto fail;}
        if(problem(add_dml(opt,adapter)))goto fail;
    }
    TRY(CreateSession(env,path,opt,out));
    api->ReleaseSessionOptions(opt);
    return 0;
fail:
    if (opt) api->ReleaseSessionOptions(opt);
    return -1;
}
PUBLIC void echo_close(OrtSession *s) {
    if(s) api->ReleaseSession(s);
}
PUBLIC int echo_outputs(OrtSession *s, size_t *n) {
    return problem(api->SessionGetOutputCount(s,n)) ? -1:0;
}
PUBLIC int echo_output_name(OrtSession *s,size_t i,char *dst,size_t capacity) {
    char *name=NULL;
    if(problem(api->SessionGetOutputName(s,i,allocator,&name))) return -1;
    size_t size=strlen(name)+1;
    if (size<=capacity) memcpy(dst,name,size);
    allocator->Free(allocator,name);
    return size>capacity ? err("Output name is too long") : 0;
}
PUBLIC void echo_release(Tensor *out, size_t n) {
    for(size_t j=0;j<n;j++) if(out[j].owner) {
        api->ReleaseValue(out[j].owner);
        out[j].owner=NULL;
    }
}
PUBLIC int echo_run(OrtSession *s,size_t ni,const char *const *names,const Tensor *in,
                    size_t no,const char *const *want,Tensor *out) {
    OrtValue *inputs[128]={0}, *outputs[128]={0};
    OrtTensorTypeAndShapeInfo *shape=NULL;
    int result=-1;
    if(ni>128 || no>128 || !no) return err("Unsupported tensor count");
    for (size_t i=0;i<ni;i++) {
        if(in[i].rank<0 || in[i].rank>16) {err("Input rank out of bounds");goto fail;}
        TRY(CreateTensorWithDataAsOrtValue(memory,in[i].data,in[i].count,in[i].shape,
                          (size_t)in[i].rank,(ONNXTensorElementDataType)in[i].kind,&inputs[i]));
    }
    TRY(Run(s,NULL,names,(const OrtValue *const *)inputs,ni,want,no,outputs));
    for(size_t i=0;i<no;i++) {
        size_t rank;
        ONNXTensorElementDataType kind;
        TRY(GetTensorTypeAndShape(outputs[i],&shape));
        TRY(GetDimensionsCount(shape,&rank));
        if(rank>16) {err("Unsupported output rank");goto fail;}
        TRY(GetDimensions(shape,out[i].shape,rank));
        TRY(GetTensorShapeElementCount(shape,&out[i].count));
        TRY(GetTensorElementType(shape,&kind));
        out[i].kind=(int)kind;
        out[i].rank=(int)rank;
        api->ReleaseTensorTypeAndShapeInfo(shape);
        shape=NULL;
        TRY(GetTensorMutableData(outputs[i],&out[i].data));
    }
    for(size_t i=0;i<no;i++){out[i].owner=outputs[i];outputs[i]=NULL;}
    result=0;
fail:
    if(shape) api->ReleaseTensorTypeAndShapeInfo(shape);
    for(size_t i=0;i<ni;i++) if(inputs[i])api->ReleaseValue(inputs[i]);
    for(size_t i=0;i<no;i++) if(outputs[i])api->ReleaseValue(outputs[i]);
    return result;
}
