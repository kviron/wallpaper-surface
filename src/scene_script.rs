//! Experimental isolated synchronous SceneScript subset. Only explicit source
//! supplied by a trusted host; no WASI, filesystem, network, host callbacks,
//! module imports or asynchronous task execution. Default off.
use crate::{
    dynamics::{CivilTime, ClockInput, LayerPatch, NumericField, Tick, Timing},
    runtime::{
        Actions, DispatchReport, Event, HostEvent, RuntimeAdapter, RuntimeBudget, RuntimeError,
        RuntimeSession, Snapshot, TimerCommand, UserValue,
    },
    scene::{PatchGrant, PatchProperty, PatchTarget, Scene, SceneError},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use wasmtime::{
    Config, Engine, Instance, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, Trap,
    TypedFunc, UpdateDeadline,
};

#[cfg(feature = "scene-json")]
#[path = "script_group.rs"]
pub(crate) mod group;

const GUEST: &[u8] = include_bytes!("../guest/scene-script/scene_guest.wasm");
const GUEST_SHA256: [u8; 32] = [
    0x12, 0x89, 0xc8, 0x26, 0x66, 0x3d, 0xe0, 0x69, 0xc9, 0x37, 0xec, 0x17, 0x2c, 0x80, 0x60, 0x61,
    0x0d, 0xc5, 0x9f, 0x65, 0xd8, 0x81, 0x06, 0x19, 0xfb, 0x64, 0x0f, 0x44, 0x99, 0xee, 0x36, 0xda,
];
const GUEST_MIN_MEMORY: usize = 18 * 65536;
const GUEST_MAX_MEMORY: usize = 16384 * 65536;
const GUEST_TABLE: usize = 512;
const ENGINE_TIMER_BASE: u64 = 1u64 << 63;
const TIMER_COMMAND_BYTES: usize = 32;
const GUEST_MAX_JS_STACK: u32 = 512 * 1024;
#[derive(Clone, Copy, Debug)]
pub struct SceneScriptBudget {
    /// Hard Wasmtime linear-memory limit, strictly below guest's 1 GiB ABI ceiling.
    pub wasm_memory_bytes: usize,
    /// QuickJS heap limit within the Wasmtime linear-memory cap.
    pub heap_bytes: u32,
    /// Guest stack within the reactor's reserved 1 MiB C stack.
    pub stack_bytes: u32,
    pub input_bytes: u32,
    pub output_bytes: u32,
    /// Wasm instructions per initialization or callback, including JSON crossing.
    pub fuel: u64,
    pub timeout: Duration,
}
#[derive(Debug, PartialEq, Eq)]
pub enum SceneScriptError {
    Budget,
    InvalidClock,
    InvalidGuest,
    Engine,
    Fuel,
    Timeout,
    Cancelled,
    Guest,
    Trap,
    InvalidOutput,
    UnsupportedEvent,
    Closed,
    Runtime(RuntimeError),
    Scene(SceneError),
}
impl From<RuntimeError> for SceneScriptError {
    fn from(v: RuntimeError) -> Self {
        Self::Runtime(v)
    }
}
impl From<SceneError> for SceneScriptError {
    fn from(v: SceneError) -> Self {
        Self::Scene(v)
    }
}
impl std::fmt::Display for SceneScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SceneScriptError {}

fn clock_values(input: ClockInput) -> Result<(i64, i64, i32), SceneScriptError> {
    CivilTime::from_utc_millis(input.utc_millis, input.offset_minutes)
        .map_err(|_| SceneScriptError::InvalidClock)?;
    Ok((
        input
            .utc_millis
            .checked_mul(1_000_000)
            .ok_or(SceneScriptError::InvalidClock)?,
        i64::try_from(input.monotonic.as_nanos()).map_err(|_| SceneScriptError::InvalidClock)?,
        i32::from(input.offset_minutes),
    ))
}
impl SceneScriptBudget {
    fn validate(self) -> Result<(), SceneScriptError> {
        if self.wasm_memory_bytes < GUEST_MIN_MEMORY
            || self.wasm_memory_bytes >= GUEST_MAX_MEMORY
            || self.heap_bytes == 0
            || self.heap_bytes as usize > self.wasm_memory_bytes
            || self.stack_bytes == 0
            || self.stack_bytes > GUEST_MAX_JS_STACK
            || self.input_bytes == 0
            || self.output_bytes == 0
            || self.input_bytes as usize > self.wasm_memory_bytes
            || self.output_bytes as usize > self.wasm_memory_bytes
            || self.fuel == 0
            || self.timeout.is_zero()
        {
            return Err(SceneScriptError::Budget);
        }
        Ok(())
    }
}
struct Compiled {
    engine: Engine,
    module: Module,
}
static COMPILED: OnceLock<Option<Compiled>> = OnceLock::new();
fn compiled() -> Result<&'static Compiled, SceneScriptError> {
    COMPILED
        .get_or_init(|| {
            let digest: [u8; 32] = Sha256::digest(GUEST).into();
            if digest != GUEST_SHA256 {
                return None;
            }
            let mut config = Config::new();
            config
                .consume_fuel(true)
                .epoch_interruption(true)
                .max_wasm_stack(512 * 1024)
                .wasm_memory64(false)
                .wasm_multi_memory(false);
            let engine = Engine::new(&config).ok()?;
            // Never accepts arbitrary guest modules at runtime: exact bundled
            // artifact provenance and static import manifest are in guest/.
            let module = Module::new(&engine, GUEST).ok()?;
            if module.imports().next().is_some() {
                return None;
            }
            let names: BTreeSet<_> = module.exports().map(|e| e.name().to_owned()).collect();
            let expected: BTreeSet<_> = [
                "memory",
                "_initialize",
                "ws_time",
                "ws_frame",
                "ws_timer_ptr",
                "ws_timer_count",
                "ws_init",
                "ws_input",
                "ws_load",
                "ws_call",
                "ws_output_ptr",
                "ws_output_len",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect();
            if names != expected {
                return None;
            }
            Some(Compiled { engine, module })
        })
        .as_ref()
        .ok_or(SceneScriptError::InvalidGuest)
}
/// Synchronous trusted module compilation only, no guest instantiation or JS.
/// Host must call from a preparation worker, never UI or frame thread.
/// Session construction may otherwise compile on first use and must also run
/// off the frame/UI thread.
pub fn prepare_scene_script_backend(cancel: &AtomicBool) -> Result<(), SceneScriptError> {
    cancelled(cancel)?;
    compiled()?;
    cancelled(cancel)
}
struct StoreData {
    limits: StoreLimits,
}
const CANCEL: u8 = 1;
const TIMEOUT: u8 = 2;
fn reason(code: u8) -> Option<SceneScriptError> {
    match code {
        CANCEL => Some(SceneScriptError::Cancelled),
        TIMEOUT => Some(SceneScriptError::Timeout),
        _ => None,
    }
}
fn cancelled(flag: &AtomicBool) -> Result<(), SceneScriptError> {
    if flag.load(Ordering::Acquire) {
        Err(SceneScriptError::Cancelled)
    } else {
        Ok(())
    }
}
fn trap(error: wasmtime::Error) -> SceneScriptError {
    if error.downcast_ref::<Trap>() == Some(&Trap::OutOfFuel) {
        SceneScriptError::Fuel
    } else {
        SceneScriptError::Trap
    }
}
/// A shared trusted compiled module; each session holds its own Store, limits
/// and interruption flag. Unrelated epoch events extend another store's
/// deadline unless that store's own flag was set.
fn invoke<T>(
    store: &mut Store<StoreData>,
    interrupt: &Arc<AtomicU8>,
    budget: SceneScriptBudget,
    cancel: &AtomicBool,
    operation: impl FnOnce(&mut Store<StoreData>) -> Result<T, SceneScriptError>,
) -> Result<T, SceneScriptError> {
    cancelled(cancel)?;
    let deadline = Instant::now()
        .checked_add(budget.timeout)
        .ok_or(SceneScriptError::Budget)?;
    interrupt.store(0, Ordering::Release);
    store
        .set_fuel(budget.fuel)
        .map_err(|_| SceneScriptError::Engine)?;
    store.set_epoch_deadline(1);
    let engine = store.engine().clone();
    let done = (Mutex::new(false), Condvar::new());
    thread::scope(|scope| {
        let done_ref = &done;
        let flag = interrupt.clone();
        let watchdog = thread::Builder::new()
            .spawn_scoped(scope, move || {
                let (mut done, cv) = (
                    done_ref.0.lock().unwrap_or_else(|e| e.into_inner()),
                    &done_ref.1,
                );
                while !*done {
                    let code = if cancel.load(Ordering::Acquire) {
                        CANCEL
                    } else if Instant::now() >= deadline {
                        TIMEOUT
                    } else {
                        0
                    };
                    if code != 0 {
                        // Retain the first observed local interruption reason.
                        let _ = flag.compare_exchange(0, code, Ordering::AcqRel, Ordering::Acquire);
                    }
                    let wait = if flag.load(Ordering::Acquire) != 0 {
                        // Repeat until the call acknowledges completion. A
                        // concurrent unrelated epoch callback may otherwise
                        // rearm relative to our first increment and miss it.
                        engine.increment_epoch();
                        Duration::from_millis(5)
                    } else {
                        deadline
                            .saturating_duration_since(Instant::now())
                            .min(Duration::from_millis(5))
                    };
                    done = cv
                        .wait_timeout(done, wait)
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
            })
            .map_err(|_| SceneScriptError::Engine)?;
        struct Notify<'a>(&'a (Mutex<bool>, Condvar));
        impl Drop for Notify<'_> {
            fn drop(&mut self) {
                *self.0.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
                self.0.1.notify_one();
            }
        }
        let notify = Notify(&done);
        let result = operation(store);
        drop(notify);
        watchdog.join().map_err(|_| SceneScriptError::Engine)?;
        if let Some(error) = reason(interrupt.load(Ordering::Acquire)) {
            return Err(error);
        }
        cancelled(cancel)?;
        if Instant::now() >= deadline {
            return Err(SceneScriptError::Timeout);
        }
        result
    })
}
type InitArgs = (i32, i32, i64, i64, i64, i32, i32, i32, i32, i32);
struct GuestFunctions {
    init: TypedFunc<InitArgs, i32>,
    initialize: TypedFunc<(), ()>,
    time: TypedFunc<(i64, i64, i32), i32>,
    frame: TypedFunc<(f64, f64, f64), i32>,
    timer_ptr: TypedFunc<(), i32>,
    timer_count: TypedFunc<(), i32>,
    input: TypedFunc<i32, i32>,
    load: TypedFunc<(), i32>,
    call: TypedFunc<i32, i32>,
    out_ptr: TypedFunc<(), i32>,
    out_len: TypedFunc<(), i32>,
    memory: Memory,
}
impl GuestFunctions {
    fn new(store: &mut Store<StoreData>, instance: Instance) -> Result<Self, SceneScriptError> {
        macro_rules! function {
            ($name:literal,$args:ty,$ret:ty) => {
                instance
                    .get_typed_func::<$args, $ret>(&mut *store, $name)
                    .map_err(|_| SceneScriptError::InvalidGuest)?
            };
        }
        Ok(Self {
            initialize: function!("_initialize", (), ()),
            init: function!("ws_init", InitArgs, i32),
            frame: function!("ws_frame", (f64, f64, f64), i32),
            timer_ptr: function!("ws_timer_ptr", (), i32),
            timer_count: function!("ws_timer_count", (), i32),
            time: function!("ws_time", (i64, i64, i32), i32),
            input: function!("ws_input", i32, i32),
            load: function!("ws_load", (), i32),
            call: function!("ws_call", i32, i32),
            out_ptr: function!("ws_output_ptr", (), i32),
            out_len: function!("ws_output_len", (), i32),
            memory: instance
                .get_memory(&mut *store, "memory")
                .ok_or(SceneScriptError::InvalidGuest)?,
        })
    }
    fn put(
        &self,
        store: &mut Store<StoreData>,
        bytes: &[u8],
        limit: u32,
    ) -> Result<(), SceneScriptError> {
        if bytes.len() > limit as usize {
            return Err(SceneScriptError::Budget);
        }
        let ptr = self
            .input
            .call(&mut *store, bytes.len() as i32)
            .map_err(trap)? as u32 as usize;
        if ptr == 0 {
            return Err(SceneScriptError::Guest);
        }
        self.memory
            .write(store, ptr, bytes)
            .map_err(|_| SceneScriptError::InvalidGuest)
    }
}
#[derive(Clone, Copy)]
struct GuestFrame {
    day: f64,
    active: f64,
    delta: f64,
}
impl From<Snapshot<'_>> for GuestFrame {
    fn from(s: Snapshot<'_>) -> Self {
        Self {
            day: s.time_of_day(),
            active: s.runtime(),
            delta: s.frame_time(),
        }
    }
}
struct CallbackResult {
    json: Option<Vec<u8>>,
    timers: Vec<TimerCommand>,
}
struct Vm {
    store: Store<StoreData>,
    func: GuestFunctions,
    budget: SceneScriptBudget,
    interrupt: Arc<AtomicU8>,
    action_limit: usize,
}
impl Vm {
    fn new_with_grants(
        source: &str,
        input: ClockInput,
        seed: u64,
        b: SceneScriptBudget,
        timers: usize,
        actions: usize,
        cancel: &AtomicBool,
    ) -> Result<Self, SceneScriptError> {
        b.validate()?;
        let timer_limit = u32::try_from(timers).map_err(|_| SceneScriptError::Budget)?;
        let action_limit = u32::try_from(actions).map_err(|_| SceneScriptError::Budget)?;
        if actions
            .checked_mul(TIMER_COMMAND_BYTES)
            .is_none_or(|n| n > b.wasm_memory_bytes)
        {
            return Err(SceneScriptError::Budget);
        }
        cancelled(cancel)?;
        if source.is_empty()
            || source.len() > b.input_bytes as usize
            || source.as_bytes().contains(&0)
        {
            return Err(SceneScriptError::Budget);
        }
        let (wall, mono, east) = clock_values(input)?;
        let c = compiled()?;
        cancelled(cancel)?;
        let interrupt = Arc::new(AtomicU8::new(0));
        let limits = StoreLimitsBuilder::new()
            .memory_size(b.wasm_memory_bytes)
            .table_elements(GUEST_TABLE)
            .instances(1)
            .tables(1)
            .memories(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(&c.engine, StoreData { limits });
        store.limiter(|s| &mut s.limits);
        let own = interrupt.clone();
        store.epoch_deadline_callback(move |_| {
            Ok(if own.load(Ordering::Acquire) != 0 {
                UpdateDeadline::Interrupt
            } else {
                UpdateDeadline::Continue(1)
            })
        });
        let func = invoke(&mut store, &interrupt, b, cancel, |s| {
            let instance = Instance::new(&mut *s, &c.module, &[]).map_err(trap)?;
            let func = GuestFunctions::new(s, instance)?;
            func.initialize.call(&mut *s, ()).map_err(trap)?;
            if func
                .init
                .call(
                    &mut *s,
                    (
                        b.heap_bytes as i32,
                        b.stack_bytes as i32,
                        seed as i64,
                        wall,
                        mono,
                        east,
                        b.input_bytes as i32,
                        b.output_bytes as i32,
                        timer_limit as i32,
                        action_limit as i32,
                    ),
                )
                .map_err(trap)?
                != 0
            {
                return Err(SceneScriptError::Guest);
            }
            func.put(s, source.as_bytes(), b.input_bytes)?;
            if func.load.call(s, ()).map_err(trap)? != 0 {
                return Err(SceneScriptError::Guest);
            }
            Ok(func)
        })?;
        Ok(Self {
            store,
            func,
            budget: b,
            interrupt,
            action_limit: actions,
        })
    }
    #[cfg(test)]
    fn new(
        source: &str,
        input: ClockInput,
        seed: u64,
        b: SceneScriptBudget,
        cancel: &AtomicBool,
    ) -> Result<Self, SceneScriptError> {
        Self::new_with_grants(source, input, seed, b, 8, 16, cancel)
    }
    #[cfg(test)]
    fn call(
        &mut self,
        event: i32,
        value: &Value,
        input: ClockInput,
        cancel: &AtomicBool,
    ) -> Result<Option<Vec<u8>>, SceneScriptError> {
        self.call_with_frame(
            event,
            value,
            input,
            GuestFrame {
                day: 0.5,
                active: 1.0,
                delta: 0.01,
            },
            cancel,
        )
        .map(|result| result.json)
    }
    fn call_with_frame(
        &mut self,
        event: i32,
        value: &Value,
        input: ClockInput,
        frame: GuestFrame,
        cancel: &AtomicBool,
    ) -> Result<CallbackResult, SceneScriptError> {
        let b = self.budget;
        let (wall, mono, east) = clock_values(input)?;
        // Host has already checked runtime property sizes/counts. Bound JSON
        // serialization itself, rather than allocate unbounded then check.
        let mut bytes = BoundedJson {
            bytes: Vec::new(),
            limit: b.input_bytes as usize,
        };
        serde_json::to_writer(&mut bytes, value).map_err(|_| SceneScriptError::Budget)?;
        let f = &self.func;
        invoke(&mut self.store, &self.interrupt, b, cancel, |s| {
            if f.time.call(&mut *s, (wall, mono, east)).map_err(trap)? != 0 {
                return Err(SceneScriptError::InvalidClock);
            }
            if f.frame
                .call(&mut *s, (frame.day, frame.active, frame.delta))
                .map_err(trap)?
                != 0
            {
                return Err(SceneScriptError::InvalidClock);
            }
            f.put(s, &bytes.bytes, b.input_bytes)?;
            let json = match f.call.call(&mut *s, event).map_err(trap)? {
                1 => None,
                0 => {
                    let ptr = f.out_ptr.call(&mut *s, ()).map_err(trap)? as u32 as usize;
                    let len = f.out_len.call(&mut *s, ()).map_err(trap)? as u32 as usize;
                    if ptr == 0 || len == 0 || len > b.output_bytes as usize {
                        return Err(SceneScriptError::InvalidOutput);
                    }
                    let end = ptr
                        .checked_add(len)
                        .ok_or(SceneScriptError::InvalidOutput)?;
                    let view = f
                        .memory
                        .data(&*s)
                        .get(ptr..end)
                        .ok_or(SceneScriptError::InvalidOutput)?;
                    let mut out = Vec::new();
                    out.try_reserve_exact(len)
                        .map_err(|_| SceneScriptError::Budget)?;
                    out.extend_from_slice(view);
                    Some(out)
                }
                _ => return Err(SceneScriptError::Guest),
            };
            // Timer records are also valid on no-property-result status 1.
            let count = f.timer_count.call(&mut *s, ()).map_err(trap)? as u32 as usize;
            if count > self.action_limit {
                return Err(SceneScriptError::Budget);
            }
            let ptr = f.timer_ptr.call(&mut *s, ()).map_err(trap)? as u32 as usize;
            let timers = if count == 0 {
                if ptr != 0 {
                    return Err(SceneScriptError::InvalidOutput);
                }
                Vec::new()
            } else {
                if ptr == 0 {
                    return Err(SceneScriptError::InvalidOutput);
                }
                let len = count
                    .checked_mul(TIMER_COMMAND_BYTES)
                    .ok_or(SceneScriptError::InvalidOutput)?;
                let end = ptr
                    .checked_add(len)
                    .ok_or(SceneScriptError::InvalidOutput)?;
                let view = f
                    .memory
                    .data(s)
                    .get(ptr..end)
                    .ok_or(SceneScriptError::InvalidOutput)?;
                decode_engine_timers(view, count, self.action_limit)?
            };
            Ok(CallbackResult { json, timers })
        })
    }
}
fn decode_engine_timers(
    bytes: &[u8],
    count: usize,
    limit: usize,
) -> Result<Vec<TimerCommand>, SceneScriptError> {
    if count > limit {
        return Err(SceneScriptError::Budget);
    }
    if count.checked_mul(TIMER_COMMAND_BYTES) != Some(bytes.len()) {
        return Err(SceneScriptError::InvalidOutput);
    }
    let mut out = Vec::new();
    out.try_reserve_exact(count)
        .map_err(|_| SceneScriptError::Budget)?;
    for item in bytes.as_chunks::<32>().0 {
        let id = u64::from_le_bytes(item[0..8].try_into().unwrap());
        let delay = u64::from_le_bytes(item[8..16].try_into().unwrap());
        let repeat = u64::from_le_bytes(item[16..24].try_into().unwrap());
        let kind = u32::from_le_bytes(item[24..28].try_into().unwrap());
        let reserved = u32::from_le_bytes(item[28..32].try_into().unwrap());
        if id < ENGINE_TIMER_BASE || reserved != 0 {
            return Err(SceneScriptError::InvalidOutput);
        }
        out.push(match kind {
            1 if repeat == 0 || repeat == delay => TimerCommand::Schedule {
                id,
                delay: Duration::from_nanos(delay),
                repeat: (repeat != 0).then(|| Duration::from_nanos(repeat)),
            },
            2 if delay == 0 && repeat == 0 => TimerCommand::Cancel { id },
            _ => return Err(SceneScriptError::InvalidOutput),
        });
    }
    Ok(out)
}
struct BoundedJson {
    bytes: Vec<u8>,
    limit: usize,
}
impl std::io::Write for BoundedJson {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self
            .bytes
            .len()
            .checked_add(data.len())
            .is_none_or(|n| n > self.limit)
        {
            return Err(std::io::Error::other("JSON budget"));
        }
        let next = self.bytes.len() + data.len();
        if next > self.bytes.capacity() {
            let capacity = next
                .max(self.bytes.capacity().saturating_mul(2))
                .min(self.limit);
            self.bytes
                .try_reserve_exact(capacity - self.bytes.len())
                .map_err(std::io::Error::other)?;
        }
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    actions: Vec<WireAction>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum WireAction {
    Text {
        layer: String,
        value: String,
    },
    Opacity {
        layer: String,
        value: f64,
    },
    Schedule {
        id: String,
        delay_ms: String,
        #[serde(default)]
        repeat_ms: Option<String>,
    },
    Cancel {
        id: String,
    },
}
fn decimal(s: &str) -> Result<u64, SceneScriptError> {
    if s.is_empty() || s.len() > 20 || !s.bytes().all(|c| c.is_ascii_digit()) {
        return Err(SceneScriptError::InvalidOutput);
    }
    s.parse().map_err(|_| SceneScriptError::InvalidOutput)
}
fn sdk_timer_id(s: &str) -> Result<u64, SceneScriptError> {
    let id = decimal(s)?;
    if id >= ENGINE_TIMER_BASE {
        return Err(SceneScriptError::InvalidOutput);
    }
    Ok(id)
}
fn patch_value(p: &LayerPatch) -> Value {
    match p {
        LayerPatch::Text { value, .. } => json!(value),
        LayerPatch::Numeric { value, .. } => json!(value),
    }
}
fn target_of(p: &LayerPatch) -> PatchTarget {
    match p {
        LayerPatch::Text { layer, .. } => PatchTarget {
            layer: *layer,
            property: PatchProperty::Text,
        },
        LayerPatch::Numeric { layer, .. } => PatchTarget {
            layer: *layer,
            property: PatchProperty::Opacity,
        },
    }
}
fn parse_actions(
    bytes: &[u8],
    binding: Option<PatchTarget>,
    allow_primitive: bool,
    action_budget: usize,
) -> Result<Actions, SceneScriptError> {
    let mut actions = Actions::default();
    match bytes.first() {
        Some(b'{') => {
            let response: Response =
                serde_json::from_slice(bytes).map_err(|_| SceneScriptError::InvalidOutput)?;
            if response.actions.len() > action_budget {
                return Err(SceneScriptError::Budget);
            }
            for a in response.actions {
                match a {
                    WireAction::Text { layer, value } => actions.patches.push(LayerPatch::Text {
                        layer: decimal(&layer)?,
                        value,
                    }),
                    WireAction::Opacity { layer, value } => {
                        actions.patches.push(LayerPatch::Numeric {
                            layer: decimal(&layer)?,
                            field: NumericField::Opacity,
                            value,
                        })
                    }
                    WireAction::Schedule {
                        id,
                        delay_ms,
                        repeat_ms,
                    } => actions.timers.push(TimerCommand::Schedule {
                        id: sdk_timer_id(&id)?,
                        delay: Duration::from_millis(decimal(&delay_ms)?),
                        repeat: repeat_ms
                            .as_deref()
                            .map(decimal)
                            .transpose()?
                            .map(Duration::from_millis),
                    }),
                    WireAction::Cancel { id } => actions.timers.push(TimerCommand::Cancel {
                        id: sdk_timer_id(&id)?,
                    }),
                }
            }
        }
        _ if allow_primitive && binding.is_some() => {
            if action_budget == 0 {
                return Err(SceneScriptError::Budget);
            }
            let t = binding.unwrap();
            let patch = match t.property {
                PatchProperty::Text => LayerPatch::Text {
                    layer: t.layer,
                    value: serde_json::from_slice(bytes)
                        .map_err(|_| SceneScriptError::InvalidOutput)?,
                },
                PatchProperty::Opacity => LayerPatch::Numeric {
                    layer: t.layer,
                    field: NumericField::Opacity,
                    value: serde_json::from_slice(bytes)
                        .map_err(|_| SceneScriptError::InvalidOutput)?,
                },
            };
            actions.patches.push(patch);
        }
        _ => return Err(SceneScriptError::InvalidOutput),
    }
    Ok(actions)
}
fn property_json<'a>(
    properties: impl Iterator<Item = (&'a String, &'a UserValue)> + Clone,
    limit: usize,
) -> Result<Value, SceneScriptError> {
    // Refuse oversized trusted host staging copies before cloning strings.
    // The following bounded serializer checks the exact escaped JSON size.
    let mut logical = 2usize;
    for (key, value) in properties.clone() {
        let minimum = match value {
            UserValue::Text(s) => s.len(),
            UserValue::Bool(_) => 1,
            UserValue::Number(_) => 1,
            UserValue::Vec3(_) => 7,
        };
        logical = logical
            .checked_add(key.len())
            .and_then(|n| n.checked_add(minimum))
            .and_then(|n| n.checked_add(3))
            .filter(|n| *n <= limit)
            .ok_or(SceneScriptError::Budget)?;
    }
    Ok(Value::Object(
        properties
            .map(|(k, v)| {
                (
                    k.clone(),
                    match v {
                        UserValue::Bool(b) => json!(b),
                        UserValue::Number(n) => json!(n),
                        UserValue::Text(s) => json!(s),
                        UserValue::Vec3(v) => json!({"x":v[0],"y":v[1],"z":v[2]}),
                    },
                )
            })
            .collect(),
    ))
}
struct Adapter<'a> {
    vm: &'a mut Vm,
    cancel: &'a AtomicBool,
    clock: ClockInput,
    binding: Option<PatchTarget>,
    value: Value,
    actions: usize,
    error: Option<SceneScriptError>,
}
impl RuntimeAdapter for Adapter<'_> {
    fn before_commit(&mut self) -> Result<(), RuntimeError> {
        cancelled(self.cancel).map_err(|e| {
            self.error = Some(e);
            RuntimeError::Adapter
        })
    }
    fn handle(
        &mut self,
        snapshot: Snapshot<'_>,
        event: Event<'_>,
    ) -> Result<Actions, RuntimeError> {
        let result = (|| {
            let (id, argument, primitive) = match event {
                Event::Init => (0, self.value.clone(), true),
                Event::Update => (1, self.value.clone(), true),
                Event::InitialProperties => (
                    2,
                    property_json(
                        snapshot.properties.iter(),
                        self.vm.budget.input_bytes as usize,
                    )?,
                    false,
                ),
                Event::Input(HostEvent::Properties(delta)) => (
                    2,
                    property_json(
                        delta.iter().map(|(key, value)| (key, value)),
                        self.vm.budget.input_bytes as usize,
                    )?,
                    false,
                ),
                Event::Timer { id, skipped } => (
                    3,
                    json!({"id":id.to_string(),"skipped":skipped.to_string()}),
                    false,
                ),
                Event::Input(_) => return Err(SceneScriptError::UnsupportedEvent),
            };
            let mut result = self.vm.call_with_frame(
                id,
                &argument,
                self.clock,
                GuestFrame::from(snapshot),
                self.cancel,
            )?;
            let mut actions = if let Some(bytes) = result.json {
                parse_actions(&bytes, self.binding, primitive, self.actions)?
            } else {
                Actions::default()
            };
            let count = actions
                .patches
                .len()
                .checked_add(actions.timers.len())
                .and_then(|n| n.checked_add(result.timers.len()))
                .filter(|n| *n <= self.actions)
                .ok_or(SceneScriptError::Budget)?;
            let _ = count;
            // Engine calls occur before the script's returned extension envelope.
            result.timers.append(&mut actions.timers);
            actions.timers = result.timers;
            for p in &actions.patches {
                if self.binding == Some(target_of(p)) {
                    self.value = patch_value(p);
                }
            }
            Ok(actions)
        })();
        result.map_err(|e| {
            self.error = Some(e);
            RuntimeError::Adapter
        })
    }
}
/// Explicit host grants and limits for one script session.
pub struct SceneScriptConfig {
    pub runtime: RuntimeBudget,
    pub sandbox: SceneScriptBudget,
    pub binding: Option<PatchTarget>,
    pub seed: u64,
}
/// Persistent single-scene runtime owning both the isolated guest Store and
/// the existing scoped patch/timer authority. No public raw evaluator path.
/// Failure revokes all future guest code and grant writes.
pub struct SceneScriptSession {
    runtime: RuntimeSession,
    grant: PatchGrant,
    vm: Option<Vm>,
    binding: Option<PatchTarget>,
    actions: usize,
}
impl SceneScriptSession {
    /// Explicit host-approved source. Optional binding is the granted property
    /// passed to init/update(value); primitive returns update only that target.
    pub fn new(
        scene: &Scene,
        grant: PatchGrant,
        properties: BTreeMap<String, UserValue>,
        source: &str,
        initial: ClockInput,
        config: SceneScriptConfig,
        cancel: &AtomicBool,
    ) -> Result<Self, SceneScriptError> {
        let SceneScriptConfig {
            runtime: runtime_budget,
            sandbox: budget,
            binding,
            seed,
        } = config;
        scene.validate_patches(&grant, &[])?;
        if let Some(target) = binding {
            scene.granted_patch_value(&grant, target, budget.input_bytes as usize)?;
        }
        let runtime = RuntimeSession::new(grant.clone(), runtime_budget, properties)?;
        let vm = Vm::new_with_grants(
            source,
            initial,
            seed,
            budget,
            runtime_budget.timers,
            runtime_budget.actions_per_frame,
            cancel,
        )?;
        Ok(Self {
            runtime,
            grant,
            vm: Some(vm),
            binding,
            actions: runtime_budget.actions_per_frame,
        })
    }
    pub fn is_active(&self) -> bool {
        self.vm.is_some() && self.grant.is_active()
    }
    pub fn close(&mut self) {
        self.runtime.close();
        self.vm.take();
    }
    /// Tick and dispatch against the same injected clock; no JS runs on paused
    /// ticks. All callback patches are validated/committed atomically by the
    /// pre-existing RuntimeSession. Host renders only the successful frame.
    pub fn advance(
        &mut self,
        scene: &mut Scene,
        input: ClockInput,
        tick: Tick,
        events: &[HostEvent],
        cancel: &AtomicBool,
    ) -> Result<(Timing, DispatchReport), SceneScriptError> {
        let result = (|| {
            if !self.is_active() {
                return Err(SceneScriptError::Closed);
            }
            cancelled(cancel)?;
            clock_values(input)?;
            scene.validate_patches(&self.grant, &[])?;
            let timing = scene.tick(input, tick)?;
            let input_limit = self
                .vm
                .as_ref()
                .ok_or(SceneScriptError::Closed)?
                .budget
                .input_bytes as usize;
            let value = if timing.paused {
                Value::Null
            } else {
                self.binding
                    .map(|t| scene.granted_patch_value(&self.grant, t, input_limit))
                    .transpose()?
                    .as_ref()
                    .map(patch_value)
                    .unwrap_or(Value::Null)
            };
            let mut adapter = Adapter {
                vm: self.vm.as_mut().ok_or(SceneScriptError::Closed)?,
                cancel,
                clock: input,
                binding: self.binding,
                value,
                actions: self.actions,
                error: None,
            };
            let report = self
                .runtime
                .advance(scene, timing, events, &mut adapter)
                .map_err(|e| adapter.error.unwrap_or(SceneScriptError::Runtime(e)))?;
            Ok((timing, report))
        })();
        if result.is_err() {
            self.close();
        }
        result
    }
}
impl Drop for SceneScriptSession {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn clock(ms: i64, mono: u64) -> ClockInput {
        ClockInput {
            utc_millis: ms,
            offset_minutes: 120,
            monotonic: Duration::from_millis(mono),
        }
    }
    fn budget() -> SceneScriptBudget {
        SceneScriptBudget {
            wasm_memory_bytes: 8 * 1024 * 1024,
            heap_bytes: 4 * 1024 * 1024,
            stack_bytes: 256 * 1024,
            input_bytes: 32 * 1024,
            output_bytes: 32 * 1024,
            fuel: 100_000_000,
            timeout: Duration::from_secs(2),
        }
    }
    fn vm(source: &str) -> Vm {
        Vm::new(
            source,
            clock(1000, 0),
            17,
            budget(),
            &AtomicBool::new(false),
        )
        .unwrap()
    }
    fn call(vm: &mut Vm) -> Result<Option<Vec<u8>>, SceneScriptError> {
        vm.call(1, &Value::Null, clock(2000, 100), &AtomicBool::new(false))
    }
    #[test]
    fn actual_guest_deterministic_time_random_and_absent_ambient_globals() {
        let src = r#"export function update() {return [Date.now(),new Date().getTimezoneOffset(),Math.random(), typeof process,typeof require,typeof fetch,typeof std,typeof os,typeof WebAssembly];}"#;
        let mut a = vm(src);
        let mut b = vm(src);
        let x = call(&mut a).unwrap().unwrap();
        let y = call(&mut b).unwrap().unwrap();
        assert_eq!(x, y);
        let value: Value = serde_json::from_slice(&x).unwrap();
        assert_eq!(value[0], json!(2000));
        assert_eq!(value[1], json!(-120));
        assert!(value[2].as_f64().unwrap() >= 0.0);
        for i in 3..9 {
            assert_eq!(value[i], json!("undefined"));
        }
        assert_ne!(call(&mut a).unwrap().unwrap(), x, "persistent JS RNG state");
        assert!(a.func.memory.data_size(&a.store) <= budget().wasm_memory_bytes);
    }
    #[test]
    fn actual_guest_denies_modules_and_pending_jobs() {
        let cancel = AtomicBool::new(false);
        for src in [
            r#"import 'fs'; export function update(){return 1}"#,
            r#"import './scene.mjs'; export function update(){return 1}"#,
            r#"import 'scene.mjs'; export function update(){return 1}"#,
            r#"await new Promise(()=>{}); export function update(){return 1}"#,
        ] {
            assert!(matches!(
                Vm::new(src, clock(1000, 0), 1, budget(), &cancel),
                Err(SceneScriptError::Guest) | Err(SceneScriptError::Trap)
            ));
        }
        let mut m = vm(r#"export function update(){return import('./scene.mjs')}"#);
        assert!(matches!(call(&mut m), Err(SceneScriptError::Guest)));
        let mut m =
            vm(r#"export function update(){Promise.resolve().then(()=>{});return "not allowed"}"#);
        assert!(matches!(call(&mut m), Err(SceneScriptError::Guest)));
    }
    #[test]
    fn actual_guest_hard_fuel_timeout_cancel_and_memory_limits() {
        let loop_script = "export function update(){while(true){} }";
        let mut f = vm(loop_script);
        f.budget.fuel = 50_000;
        assert!(matches!(call(&mut f), Err(SceneScriptError::Fuel)));
        let mut t = vm(loop_script);
        t.budget.fuel = u64::MAX / 4;
        t.budget.timeout = Duration::from_millis(20);
        assert!(matches!(call(&mut t), Err(SceneScriptError::Timeout)));
        let mut c = vm(loop_script);
        c.budget.fuel = u64::MAX / 4;
        let cancel = AtomicBool::new(false);
        thread::scope(|s| {
            s.spawn(|| {
                thread::sleep(Duration::from_millis(10));
                cancel.store(true, Ordering::Release);
            });
            let result = c.call(1, &Value::Null, clock(2000, 100), &cancel);
            assert!(matches!(result, Err(SceneScriptError::Cancelled)));
        });
        let mut m = Vm::new(
            "export function update(){ const a = new Uint8Array(2800000);return a.length; }",
            clock(1000, 0),
            1,
            SceneScriptBudget {
                wasm_memory_bytes: 3 * 1024 * 1024,
                heap_bytes: 3 * 1024 * 1024,
                ..budget()
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(matches!(
            call(&mut m),
            Err(SceneScriptError::Trap) | Err(SceneScriptError::Guest)
        ));
        assert!(m.func.memory.data_size(&m.store) <= 3 * 1024 * 1024);
    }
    #[test]
    fn concurrent_stores_interrupt_independently_and_keep_benign_store_alive() {
        let loop_script = "export function update(){while(true){} }";
        let mut a = vm(loop_script);
        let mut b = vm(loop_script);
        let mut benign =
            vm("export function update(){let sum=0;for(let i=0;i<500000;i++)sum+=i;return sum;}");
        a.budget.fuel = u64::MAX / 4;
        a.budget.timeout = Duration::from_secs(2);
        b.budget.fuel = u64::MAX / 4;
        b.budget.timeout = Duration::from_millis(40);
        benign.budget.fuel = 1_000_000_000;
        benign.budget.timeout = Duration::from_secs(2);
        let cancel = AtomicBool::new(false);
        let other = AtomicBool::new(false);
        let barrier = std::sync::Barrier::new(4);
        thread::scope(|s| {
            let x = s.spawn(|| {
                barrier.wait();
                a.call(1, &Value::Null, clock(2000, 100), &cancel)
            });
            let y = s.spawn(|| {
                barrier.wait();
                b.call(1, &Value::Null, clock(2000, 100), &other)
            });
            let z = s.spawn(|| {
                barrier.wait();
                benign.call(1, &Value::Null, clock(2000, 100), &other)
            });
            barrier.wait();
            thread::sleep(Duration::from_millis(15));
            cancel.store(true, Ordering::Release);
            assert!(matches!(
                x.join().unwrap(),
                Err(SceneScriptError::Cancelled)
            ));
            assert!(matches!(y.join().unwrap(), Err(SceneScriptError::Timeout)));
            let value: Value =
                serde_json::from_slice(&z.join().unwrap().unwrap().unwrap()).unwrap();
            assert_eq!(value, json!(124999750000u64));
        });
    }
    #[test]
    fn host_property_staging_and_serialization_budget() {
        let properties = BTreeMap::from([("message".into(), UserValue::Text("x".repeat(1024)))]);
        assert!(matches!(
            property_json(properties.iter(), 32),
            Err(SceneScriptError::Budget)
        ));
        let v = property_json(properties.iter(), 2048).unwrap();
        let mut bounded = BoundedJson {
            bytes: vec![],
            limit: 32,
        };
        assert!(serde_json::to_writer(&mut bounded, &v).is_err());
        assert!(bounded.bytes.len() <= 32);
    }
    #[test]
    fn actual_engine_properties_readonly_callback_only_and_ambient_denied() {
        let cancel = AtomicBool::new(false);
        for source in [
            "const forbidden=engine.timeOfDay;export function update(){return forbidden}",
            "engine.setTimeout(()=>{},0);export function update(){return 1}",
            "engine.setInterval(()=>{},1);export function update(){return 1}",
        ] {
            assert!(matches!(
                Vm::new(source, clock(1000, 0), 1, budget(), &cancel),
                Err(SceneScriptError::Guest) | Err(SceneScriptError::Trap)
            ));
        }
        let mut m = vm(
            "export function update(){return [engine.timeOfDay,engine.runtime,engine.frametime,Object.isExtensible(engine),typeof setTimeout,typeof fetch,typeof engine.registerAsset];}",
        );
        let bytes = call(&mut m).unwrap().unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!([0.5, 1, 0.01, false, "undefined", "undefined", "undefined"])
        );
        let mut m = vm("export function update(){engine.runtime=42;return engine.runtime;}");
        assert!(matches!(call(&mut m), Err(SceneScriptError::Guest)));
    }
    #[test]
    fn engine_binary_record_validation_and_reserved_wire_namespace() {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&ENGINE_TIMER_BASE.to_le_bytes());
        bytes[8..16].copy_from_slice(&7u64.to_le_bytes());
        bytes[16..24].copy_from_slice(&7u64.to_le_bytes());
        bytes[24..28].copy_from_slice(&1u32.to_le_bytes());
        let actions = decode_engine_timers(&bytes, 1, 1).unwrap();
        assert!(
            matches!(actions[0],TimerCommand::Schedule{id:ENGINE_TIMER_BASE,delay,repeat:Some(repeat)} if delay==Duration::from_nanos(7)&&repeat==delay)
        );
        assert!(decode_engine_timers(&bytes, 1, 0).is_err());
        assert!(decode_engine_timers(&bytes[..31], 1, 1).is_err());
        bytes[28] = 1;
        assert!(decode_engine_timers(&bytes, 1, 1).is_err());
        bytes[28] = 0;
        bytes[16] = 8;
        assert!(decode_engine_timers(&bytes, 1, 1).is_err());
        bytes[16] = 7;
        bytes[7] = 0;
        assert!(decode_engine_timers(&bytes, 1, 1).is_err());
        assert!(
            parse_actions(
                br#"{"actions":[{"kind":"cancel","id":"9223372036854775808"}]}"#,
                None,
                false,
                8
            )
            .is_err()
        );
        assert!(
            parse_actions(
                br#"{"actions":[{"kind":"schedule","id":"9223372036854775808","delay_ms":"1"}]}"#,
                None,
                false,
                8
            )
            .is_err()
        );
    }
    #[test]
    fn actual_guest_output_and_strict_actions_contract() {
        let mut m = Vm::new(
            "export function update(){return 'x'.repeat(2000)}",
            clock(1000, 0),
            1,
            SceneScriptBudget {
                output_bytes: 64,
                ..budget()
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(matches!(call(&mut m), Err(SceneScriptError::Guest)));
        assert!(
            parse_actions(
                br#"{"actions":[{"kind":"text","layer":"1","value":"a","value":"b"}]}"#,
                None,
                false,
                8
            )
            .is_err()
        );
        assert!(
            parse_actions(
                br#"{"actions":[{"kind":"text","layer":1,"value":"a"}]}"#,
                None,
                false,
                8
            )
            .is_err()
        );
        assert!(
            parse_actions(
                br#"{"actions":[{"kind":"cancel","id":"5","extra":true}]}"#,
                None,
                false,
                8
            )
            .is_err()
        );
        assert!(
            parse_actions(
                br#"{"actions":[{"kind":"cancel","id":"5"}]}"#,
                None,
                false,
                0
            )
            .is_err()
        );
    }
}
