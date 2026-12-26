/* Original Wallpaper Surface SDK guest ABI. Copyright 2026 kviron.
 * SPDX-License-Identifier: Apache-2.0
 * QuickJS-NG is separately licensed MIT; see provenance manifest.
 * No host imports, OS APIs, script loader or asynchronous task scheduler.
 */
#include "quickjs.h"
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

static JSRuntime *rt;
static JSContext *ctx;
static JSValue module_namespace;
static int loaded, failed;
static uint8_t *input;
static uint32_t input_len, max_input, max_output;
static const char *output;
static uint32_t output_len;
static int64_t wall_ns, mono_ns;
static int32_t east_minutes;
static uint64_t random_state;
/* All guest timer handles are private to the engine namespace. The host timer
 * scheduler is the authority; the guest only holds callbacks and command data.
 * No global setTimeout, no OS timer APIs, no pending background JS jobs. */
#define ENGINE_TIMER_BASE UINT64_C(0x8000000000000000)
typedef struct {
    uint64_t id;
    JSValue callback;
    int repeating;
} TimerRecord;
typedef struct {
    uint64_t id, delay_ns, repeat_ns;
    uint32_t kind, reserved;
} TimerCommand;
_Static_assert(sizeof(TimerCommand) == 32, "timer ABI");
_Static_assert(offsetof(TimerCommand, kind) == 24, "timer ABI");
static TimerRecord *timers;
static TimerCommand *pending;
static uint32_t timer_limit, action_limit, pending_count;
static uint64_t next_timer_id = ENGINE_TIMER_BASE;
static int in_callback, frame_ready;
static double local_day, active_runtime, frame_delta;


static int64_t realtime(void *opaque) { (void)opaque; return wall_ns; }
static int64_t monotonic(void *opaque) { (void)opaque; return mono_ns; }
static int offset(void *opaque, int64_t when) {
    (void)opaque; (void)when;
    return -east_minutes; /* Current host supplied offset; not timezone history. */
}
static int random_bytes(void *opaque, uint8_t *buf, size_t len) {
    (void)opaque;
    for (size_t i = 0; i < len; ++i) {
        uint64_t x = random_state;
        x ^= x >> 12; x ^= x << 25; x ^= x >> 27;
        random_state = x;
        buf[i] = (uint8_t)((x * UINT64_C(2685821657736338717)) >> 56);
    }
    return 0;
}
/* Reject even self-imports before QuickJS's already-loaded module lookup. */
static char *deny_normalize(JSContext *c, const char *base, const char *name, void *opaque) {
    (void)base; (void)name; (void)opaque;
    JS_ThrowReferenceError(c, "Module imports are not granted");
    return NULL;
}
static JSModuleDef *deny_module(JSContext *c, const char *name, void *opaque) {
    (void)name; (void)opaque;
    JS_ThrowReferenceError(c, "External modules are not granted");
    return NULL;
}
static TimerRecord *find_timer(uint64_t id) {
    for (uint32_t i = 0; i < timer_limit; ++i)
        if (timers[i].id == id) return &timers[i];
    return NULL;
}
static void retire_timer(TimerRecord *record) {
    JS_FreeValue(ctx, record->callback);
    record->id = 0; record->callback = JS_UNDEFINED; record->repeating = 0;
}
static int push_timer(uint32_t kind, uint64_t id, uint64_t delay, uint64_t repeat) {
    if (pending_count >= action_limit) {
        failed = 1; JS_ThrowRangeError(ctx, "Timer action grant exceeded"); return -1;
    }
    pending[pending_count++] = (TimerCommand){id, delay, repeat, kind, 0};
    return 0;
}
static JSValue cancel_timer(JSContext *c, JSValueConst self, int argc,
                            JSValueConst *argv, int magic, JSValueConst *data) {
    (void)self; (void)argc; (void)argv; (void)magic;
    if (!in_callback) return JS_ThrowTypeError(c,"Engine timers require a callback");
    uint64_t id;
    if (JS_ToBigUint64(c, &id, data[0])) { failed=1; return JS_EXCEPTION; }
    TimerRecord *record = find_timer(id);
    if (!record) return JS_UNDEFINED; /* stale cancel functions are idempotent */
    retire_timer(record);
    if (push_timer(2,id,0,0)) return JS_EXCEPTION;
    return JS_UNDEFINED;
}
static JSValue engine_timer(JSContext *c, JSValueConst self, int argc,
                            JSValueConst *argv, int repeating) {
    (void)self;
    if (!in_callback) return JS_ThrowTypeError(c,"Engine timers require a callback");
    if (argc < 1 || !JS_IsFunction(c,argv[0]))
        return JS_ThrowTypeError(c,"Timer callback must be a function");
    double ms = 0;
    if (argc >= 2 && !JS_IsUndefined(argv[1])) {
        if (!JS_IsNumber(argv[1]) || JS_ToFloat64(c,&ms,argv[1]))
            return JS_ThrowTypeError(c,"Timer delay must be a number");
    }
    if (repeating && (!isfinite(ms) || ms <= 0)) return JS_NULL;
    if (!isfinite(ms) || ms < 0)
        return JS_ThrowRangeError(c,"Invalid timeout delay");
    /* Explicit nanosecond rounding up; reject representational overflow. */
    double ns = ceil(ms * 1000000.0);
    if (!isfinite(ns) || ns >= 18446744073709551616.0)
        return JS_ThrowRangeError(c,"Timer delay out of range");
    uint64_t delay = (uint64_t)ns;
    TimerRecord *record = find_timer(0);
    if (!record || next_timer_id == UINT64_MAX) {
        failed=1; return JS_ThrowRangeError(c,"Timer handle grant exceeded");
    }
    uint64_t id = next_timer_id++;
    JSValue data = JS_NewBigUint64(c,id);
    if (JS_IsException(data)) { failed=1;return data; }
    JSValue cancel = JS_NewCFunctionData(c,cancel_timer,0,0,1,&data);
    JS_FreeValue(c,data);
    if (JS_IsException(cancel)) { failed=1;return cancel; }
    if (push_timer(1,id,delay,repeating?delay:0)) {
        JS_FreeValue(c,cancel);return JS_EXCEPTION;
    }
    record->id=id;record->callback=JS_DupValue(c,argv[0]);record->repeating=repeating;
    return cancel;
}
static JSValue engine_number(JSContext *c, JSValueConst self, int argc,
                             JSValueConst *argv, int field) {
    (void)self; (void)argc; (void)argv;
    if (!in_callback) return JS_ThrowTypeError(c,"Engine properties require a callback");
    switch(field) {
        case 0: return JS_NewFloat64(c,local_day);
        case 1: return JS_NewFloat64(c,active_runtime);
        case 2: return JS_NewFloat64(c,frame_delta);
        default: return JS_ThrowInternalError(c,"Unknown engine field");
    }
}
static int install_engine(void) {
    static const char *names[]={"timeOfDay","runtime","frametime"};
    JSValue engine=JS_NewObject(ctx);
    if (JS_IsException(engine)) return -1;
    for (int i=0;i<3;i++) {
        JSAtom atom=JS_NewAtom(ctx,names[i]);
        if (atom==JS_ATOM_NULL) { JS_FreeValue(ctx,engine); return -1; }
        JSValue getter=JS_NewCFunctionMagic(ctx,engine_number,names[i],0,JS_CFUNC_generic_magic,i);
        if (JS_IsException(getter)) { JS_FreeAtom(ctx,atom);JS_FreeValue(ctx,engine);return -1; }
        int result=JS_DefinePropertyGetSet(ctx,engine,atom,getter,JS_UNDEFINED,JS_PROP_ENUMERABLE);
        JS_FreeAtom(ctx,atom);
        if (result<0) { JS_FreeValue(ctx,engine); return -1; }
    }
    static const char *methods[]={"setTimeout","setInterval"};
    for (int i=0;i<2;i++) {
        JSValue fn=JS_NewCFunctionMagic(ctx,engine_timer,methods[i],2,JS_CFUNC_generic_magic,i);
        if (JS_IsException(fn)) { JS_FreeValue(ctx,engine);return -1; }
        if (JS_DefinePropertyValueStr(ctx,engine,methods[i],fn,JS_PROP_ENUMERABLE)<0) {
            JS_FreeValue(ctx,engine);return -1;
        }
    }
    if (JS_PreventExtensions(ctx,engine)<0) { JS_FreeValue(ctx,engine);return -1; }
    JSValue global=JS_GetGlobalObject(ctx);
    if (JS_IsException(global)) { JS_FreeValue(ctx,engine);return -1; }
    int result=JS_DefinePropertyValueStr(ctx,global,"engine",engine,0);
    JS_FreeValue(ctx,global);
    return result<0?-1:0;
}
int32_t ws_frame(double day,double active,double delta) {
    if (!ctx || !loaded || failed || !isfinite(day) || day<0 || day>=1 ||
        !isfinite(active) || active<0 || active>=432000 ||
        !isfinite(delta) || delta<0) return -1;
    local_day=day;active_runtime=active;frame_delta=delta;frame_ready=1;
    return 0;
}
static int timer_id(JSValueConst arg,uint64_t *id) {
    JSValue value=JS_GetPropertyStr(ctx,arg,"id");
    if (JS_IsException(value)) return -1;
    if (!JS_IsString(value)) { JS_FreeValue(ctx,value);return -1; }
    size_t n;const char *str=JS_ToCStringLen(ctx,&n,value);
    JS_FreeValue(ctx,value);
    if (!str) return -1;
    uint64_t result=0;int error=0;
    if (!n || n>20) error=1;
    for(size_t i=0; !error && i<n; i++) {
        unsigned char c=(unsigned char)str[i];
        if (c<'0'||c>'9'||result>(UINT64_MAX-(c-'0'))/10) error=1;
        else result=result*10+(c-'0');
    }
    JS_FreeCString(ctx,str);
    if (error) return -1;
    *id=result;return 0;
}
static void clear_input(void) {
    free(input); input = NULL; input_len = 0;
}
static void clear_output(void) {
    if (output && ctx) JS_FreeCString(ctx, output);
    output = NULL; output_len = 0;
}
static int32_t fail(void) {
    failed = 1; clear_input(); clear_output();
    return -1;
}
int32_t ws_time(int64_t wall, int64_t mono, int32_t east) {
    if (failed || east < -1439 || east > 1439 || mono < 0 || (rt && mono < mono_ns)) return -1;
    wall_ns = wall; mono_ns = mono; east_minutes = east;
    return 0;
}
/* Returns 0 on success; one runtime per Wasm instance. */
int32_t ws_init(uint32_t heap_limit, uint32_t stack_limit, uint64_t seed,
                int64_t wall, int64_t mono, int32_t east,
                uint32_t input_limit, uint32_t output_limit,
                uint32_t max_timers, uint32_t max_actions) {
    if (rt || failed || !heap_limit || !stack_limit || !input_limit || !output_limit ||
        ws_time(wall, mono, east)) return -1;
    max_input = input_limit; max_output = output_limit;
    timer_limit=max_timers;action_limit=max_actions;
    if (timer_limit) { timers=calloc(timer_limit,sizeof(*timers));if (!timers) return fail(); }
    if (action_limit) { pending=calloc(action_limit,sizeof(*pending));if (!pending) return fail(); }
    random_state = seed ? seed : UINT64_C(0x9e3779b97f4a7c15);
    JSRuntimeOptions options = {0};
    options.version = JS_RUNTIME_OPTIONS_VERSION;
    options.random_bytes = random_bytes;
    options.realtime_clock = realtime;
    options.monotonic_clock = monotonic;
    options.timezone_offset = offset;
    rt = JS_NewRuntime3(&options);
    if (!rt) return fail();
    JS_SetMemoryLimit(rt, heap_limit);
    JS_SetMaxStackSize(rt, stack_limit);
    JS_SetModuleLoaderFunc(rt, deny_normalize, deny_module, NULL);
    ctx = JS_NewContext(rt);
    if (!ctx || install_engine()) return fail();
    return 0;
}
/* Host writes exactly n UTF-8 bytes to pointer, before load or call. */
uint32_t ws_input(uint32_t n) {
    if (!ctx || failed || n > max_input || n == UINT32_MAX) return 0;
    clear_input(); clear_output(); pending_count=0;
    input = malloc((size_t)n + 1);
    if (!input) { fail(); return 0; }
    input_len = n; input[n] = 0;
    return (uint32_t)(uintptr_t)input;
}
int32_t ws_load(void) {
    if (!ctx || failed || loaded || !input || !input_len) return fail();
    JSValue compiled = JS_Eval(ctx, (const char *)input, input_len,
                               "scene.mjs", JS_EVAL_TYPE_MODULE | JS_EVAL_FLAG_COMPILE_ONLY);
    clear_input();
    if (JS_IsException(compiled)) return fail();
    if (JS_VALUE_GET_TAG(compiled) != JS_TAG_MODULE) {
        JS_FreeValue(ctx, compiled); return fail();
    }
    JSModuleDef *module = JS_VALUE_GET_PTR(compiled);
    JSValue result = JS_EvalFunction(ctx, compiled);
    if (JS_IsException(result)) return fail();
    if (JS_IsPromise(result) && JS_PromiseState(ctx, result) != JS_PROMISE_FULFILLED) {
        JS_FreeValue(ctx, result); return fail();
    }
    JS_FreeValue(ctx, result);
    if (JS_IsJobPending(rt)) return fail();
    module_namespace = JS_GetModuleNamespace(ctx, module);
    if (JS_IsException(module_namespace)) return fail();
    loaded = 1;
    return 0;
}
/* 0: exact JSON result; 1: callback absent/undefined (no update);
 * -1: failed permanently, host must discard the entire Store.
 * No microtask drain: this first synchronous subset rejects pending jobs.
 */
int32_t ws_call(uint32_t event) {
    static const char *const names[] = {"init", "update", "applyUserProperties", "onTimer"};
    if (!ctx || failed || !loaded || !input || !frame_ready || event >= sizeof(names)/sizeof(names[0]))
        return fail();
    frame_ready=0;
    JSValue arg = JS_ParseJSON(ctx, (const char *)input, input_len, "event.json");
    clear_input();
    if (JS_IsException(arg)) return fail();
    int engine_event=0;
    JSValue fn;
    if (event==3) {
        uint64_t id;
        if (timer_id(arg,&id)) { JS_FreeValue(ctx,arg);return fail(); }
        if (id>=ENGINE_TIMER_BASE) {
            engine_event=1;
            TimerRecord *record=find_timer(id);
            if (!record) { JS_FreeValue(ctx,arg);return fail(); }
            fn=JS_DupValue(ctx,record->callback);
            if (!record->repeating) retire_timer(record);
        } else fn=JS_GetPropertyStr(ctx,module_namespace,names[event]);
    } else fn=JS_GetPropertyStr(ctx,module_namespace,names[event]);
    if (JS_IsException(fn)) { JS_FreeValue(ctx,arg); return fail(); }
    if (JS_IsUndefined(fn)) {
        JS_FreeValue(ctx, fn); JS_FreeValue(ctx, arg); return 1;
    }
    if (!JS_IsFunction(ctx, fn)) {
        JS_FreeValue(ctx, fn); JS_FreeValue(ctx, arg); return fail();
    }
    in_callback=1;
    JSValue value = JS_Call(ctx, fn, JS_UNDEFINED, engine_event?0:1, engine_event?NULL:&arg);
    in_callback=0;
    JS_FreeValue(ctx, fn); JS_FreeValue(ctx, arg);
    if (JS_IsException(value)) return fail();
    if (failed || JS_IsPromise(value) || JS_IsJobPending(rt)) {
        JS_FreeValue(ctx, value); return fail();
    }
    /* Engine timer return values are not property bindings. Any pending timer
     * commands are still handed to the host on a successful no-update result. */
    if (engine_event || JS_IsUndefined(value)) { JS_FreeValue(ctx, value); return 1; }
    JSValue json = JS_JSONStringify(ctx, value, JS_UNDEFINED, JS_UNDEFINED);
    JS_FreeValue(ctx,value);
    if (JS_IsException(json) || JS_IsUndefined(json) || JS_IsJobPending(rt)) {
        JS_FreeValue(ctx,json); return fail();
    }
    size_t n = 0;
    output = JS_ToCStringLen(ctx,&n,json);
    JS_FreeValue(ctx,json);
    if (!output || n > max_output) return fail();
    output_len = (uint32_t)n;
    return 0;
}
uint32_t ws_timer_ptr(void) { return failed||!pending_count?0:(uint32_t)(uintptr_t)pending; }
uint32_t ws_timer_count(void) { return failed?0:pending_count; }
uint32_t ws_output_ptr(void) { return failed ? 0 : (uint32_t)(uintptr_t)output; }
uint32_t ws_output_len(void) { return failed ? 0 : output_len; }
