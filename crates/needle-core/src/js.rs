//! JavaScript plugins (`entry = "main.js"`): QuickJS-ng through `rquickjs`, an interpreter
//! with no JIT. They run on the plugin thread beside Rhai plugins, with the same permissions
//! and the same host functions ([`HostApi`]), under limits the host sets: memory, stack, and
//! time per call. A plugin's context stays alive between calls (so what it parsed once is not
//! parsed again) until it rests for [`IDLE`] or the plugin is turned off.
//!
//! One exception, asked for with `heavy = true` in plugin.toml: [`run_heavy`] runs code in a
//! second, short-lived context with more memory and time, and no host functions.
use crate::plugin_api::{FUNCTIONS, HostApi};
use rquickjs::{CatchResultExt, CaughtError, Context, Ctx, Function, Runtime};
use serde_json::Value;
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const MB: usize = 1 << 20;
/// The most memory one plugin's context may use.
pub const MEMORY: usize = 64 * MB;
/// The most stack one call may use. The plugin thread has [`THREAD_STACK`].
pub const STACK: usize = 4 * MB;
/// The plugin thread's own stack: room for a plugin's stack, a heavy context's, and the
/// host's frames between them.
pub const THREAD_STACK: usize = 16 * MB;
/// How long one call (and loading the script) may run. Time spent in host functions (a web
/// request, a question to the listener) does not count.
pub const CALL_TIME: Duration = Duration::from_secs(5);
/// A context that has rested this long is dropped; the next call starts it again.
pub const IDLE: Duration = Duration::from_secs(10 * 60);
/// A heavy context's memory.
pub const HEAVY_MEMORY: usize = 256 * MB;
/// How long a heavy context may run.
pub const HEAVY_TIME: Duration = Duration::from_secs(15);
/// Heavy work is refused on a device with less memory than this.
pub const HEAVY_DEVICE_MIN: u64 = 3 << 30;

/// The device's memory in bytes, as the app says (0: not said).
static DEVICE_MEMORY: AtomicU64 = AtomicU64::new(0);

/// Tell the plugins how much memory this device has (the phones do, at start). Heavy work is
/// refused under [`HEAVY_DEVICE_MIN`].
pub fn set_device_memory(bytes: u64) {
    DEVICE_MEMORY.store(bytes, Ordering::Relaxed);
}

/// Whether this device may do heavy work, and why not.
pub fn heavy_allowed() -> Result<(), String> {
    let told = DEVICE_MEMORY.load(Ordering::Relaxed);
    if told == 0 {
        // A computer is assumed to have enough; a phone must say.
        if cfg!(any(target_os = "android", target_os = "ios")) {
            return Err(
                "This app did not say how much memory the device has, so heavy work is off".into(),
            );
        }
        return Ok(());
    }
    if told < HEAVY_DEVICE_MIN {
        return Err(format!(
            "This device has {:.1} GB of memory; heavy work needs at least {} GB",
            told as f64 / (1u64 << 30) as f64,
            HEAVY_DEVICE_MIN >> 30
        ));
    }
    Ok(())
}

/// The limits of one context.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub memory: usize,
    pub stack: usize,
    pub time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory: MEMORY,
            stack: STACK,
            time: CALL_TIME,
        }
    }
}

/// What the plugin's script runs in first: the host functions under their names, and
/// `console.log`.
const PRELUDE: &str = r#"
(function () {
  const host = globalThis.__needle_host;
  delete globalThis.__needle_host;
  const call = (name, args) => {
    const answer = JSON.parse(host(name, JSON.stringify(args)));
    if ("error" in answer) throw new Error(answer.error);
    return answer.ok;
  };
  for (const name of NAMES) {
    Object.defineProperty(globalThis, name, {
      value: (...args) => call(name, args), writable: true, configurable: true,
    });
  }
  const say = (...parts) => call("log", [parts.map(String).join(" ")]);
  globalThis.console = { log: say, info: say, warn: say, error: say };
  // Functions may be `function name() {}` or `const name = () => {}`.
  const find = (name) => {
    if (typeof globalThis[name] === "function") return globalThis[name];
    try {
      const f = (0, eval)(name);
      return typeof f === "function" ? f : undefined;
    } catch (e) {
      return undefined;
    }
  };
  Object.defineProperty(globalThis, "__needle_defines", {
    value: (name) => find(name) !== undefined, writable: false, configurable: false,
  });
  Object.defineProperty(globalThis, "__needle_call", {
    value: (name, json) => find(name).apply(globalThis, JSON.parse(json)),
    writable: false, configurable: false,
  });
})();
"#;

/// A running context, and what its limits watch.
struct Live {
    // Dropped in this order: the context before its runtime.
    ctx: Context,
    _rt: Runtime,
    deadline: Deadline,
    timed_out: Rc<Cell<bool>>,
    last_used: Instant,
}

/// How a call went wrong.
enum Failure {
    /// A limit stopped it: the context is dropped.
    Limit(String),
    Error(String),
}

/// When the running call must stop (none between calls).
type Deadline = Rc<Cell<Option<Instant>>>;

fn new_runtime(limits: Limits) -> Result<(Runtime, Deadline, Rc<Cell<bool>>), String> {
    let rt = Runtime::new().map_err(|e| format!("JavaScript could not start: {e}"))?;
    rt.set_memory_limit(limits.memory);
    rt.set_max_stack_size(limits.stack);
    let deadline: Deadline = Rc::default();
    let timed_out: Rc<Cell<bool>> = Rc::default();
    {
        let (deadline, timed_out) = (deadline.clone(), timed_out.clone());
        rt.set_interrupt_handler(Some(Box::new(move || {
            let stop = deadline.get().is_some_and(|until| Instant::now() > until);
            if stop {
                timed_out.set(true);
            }
            stop
        })));
    }
    Ok((rt, deadline, timed_out))
}

/// The plain words of a JavaScript error.
fn describe(error: CaughtError<'_>) -> String {
    match error {
        CaughtError::Exception(e) => e
            .message()
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| e.to_string()),
        CaughtError::Value(v) => v
            .as_string()
            .and_then(|s| s.to_string().ok())
            .unwrap_or_else(|| "The script threw something that is not an error".into()),
        CaughtError::Error(e) => e.to_string(),
    }
}

/// Run `body` with the deadline armed, and turn what stopped it into plain words.
fn guarded<T>(
    ctx: &Context,
    deadline: &Deadline,
    timed_out: &Rc<Cell<bool>>,
    time: Duration,
    memory: usize,
    body: impl for<'js> FnOnce(&Ctx<'js>) -> Result<T, String>,
) -> Result<T, Failure> {
    timed_out.set(false);
    deadline.set(Some(Instant::now() + time));
    let out = ctx.with(|ctx| body(&ctx));
    deadline.set(None);
    out.map_err(|message| {
        let lower = message.to_lowercase();
        if timed_out.get() || lower == "interrupted" {
            Failure::Limit(format!(
                "it ran for more than {} seconds and was stopped",
                time.as_secs_f64()
            ))
        } else if lower.contains("out of memory") {
            Failure::Limit(format!(
                "it used more than {} MB of memory and was stopped",
                memory / MB
            ))
        } else if lower.contains("stack size exceeded") || lower.contains("stack overflow") {
            Failure::Limit("it called itself too deeply and was stopped".into())
        } else {
            Failure::Error(message)
        }
    })
}

/// A value's JSON, read into a Rust value (`undefined` is null).
fn to_json<'js>(ctx: &Ctx<'js>, value: rquickjs::Value<'js>) -> Result<Value, String> {
    let value = if value.is_promise() {
        let promise: rquickjs::Promise = value.get().map_err(|e| e.to_string())?;
        promise
            .finish::<rquickjs::Value>()
            .catch(ctx)
            .map_err(|e| match e {
                CaughtError::Error(rquickjs::Error::WouldBlock) => {
                    "it waits for something that never comes".to_string()
                }
                other => describe(other),
            })?
    } else {
        value
    };
    let text = ctx
        .json_stringify(value)
        .catch(ctx)
        .map_err(describe)?
        .map(|s| s.to_string())
        .transpose()
        .map_err(|e| e.to_string())?;
    match text {
        None => Ok(Value::Null),
        Some(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
    }
}

/// One JavaScript plugin.
pub(crate) struct JsPlugin {
    api: Arc<HostApi>,
    source: String,
    file: String,
    limits: Limits,
    live: Option<Live>,
}

impl JsPlugin {
    pub fn new(api: Arc<HostApi>, file: &str, source: String) -> Self {
        Self::with_limits(api, file, source, Limits::default())
    }

    pub fn with_limits(api: Arc<HostApi>, file: &str, source: String, limits: Limits) -> Self {
        Self {
            api,
            source,
            file: file.to_string(),
            limits,
            live: None,
        }
    }

    /// Whether its context is running now.
    #[cfg(test)]
    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// Start the context and run the script's top level (when it is not running already).
    pub fn start(&mut self) -> Result<(), String> {
        if self.live.is_some() {
            return Ok(());
        }
        let (rt, deadline, timed_out) = new_runtime(self.limits)?;
        let ctx = Context::full(&rt).map_err(|e| format!("JavaScript could not start: {e}"))?;
        let api = self.api.clone();
        let paused = deadline.clone();
        let (source, file) = (self.source.clone(), self.file.clone());
        let prelude = PRELUDE.replace(
            "NAMES",
            &serde_json::to_string(FUNCTIONS).unwrap_or_else(|_| "[]".into()),
        );
        let started = guarded(
            &ctx,
            &deadline,
            &timed_out,
            self.limits.time,
            self.limits.memory,
            move |ctx| {
                let host =
                    Function::new(ctx.clone(), move |name: String, args: String| -> String {
                        // Time in the host (a web request, a question) does not count.
                        let began = Instant::now();
                        let args: Vec<Value> = serde_json::from_str(&args).unwrap_or_default();
                        let answer = match api.call_json(&name, &args) {
                            Ok(value) => serde_json::json!({ "ok": value }),
                            Err(error) => serde_json::json!({ "error": error }),
                        };
                        if let Some(until) = paused.get() {
                            paused.set(Some(until + began.elapsed()));
                        }
                        answer.to_string()
                    })
                    .map_err(|e| e.to_string())?;
                ctx.globals()
                    .set("__needle_host", host)
                    .map_err(|e| e.to_string())?;
                ctx.eval::<(), _>(prelude).catch(ctx).map_err(describe)?;
                let mut options = rquickjs::context::EvalOptions::default();
                options.global = true;
                options.strict = false;
                options.filename = Some(file);
                ctx.eval_with_options::<(), _>(source, options)
                    .catch(ctx)
                    .map_err(describe)
            },
        );
        match started {
            Ok(()) => {
                self.live = Some(Live {
                    ctx,
                    _rt: rt,
                    deadline,
                    timed_out,
                    last_used: Instant::now(),
                });
                Ok(())
            }
            Err(Failure::Limit(why)) => Err(format!("{} could not start: {why}", self.file)),
            Err(Failure::Error(why)) => Err(why),
        }
    }

    /// Whether the script defines a function with this name.
    pub fn defines(&mut self, name: &str) -> bool {
        if self.start().is_err() {
            return false;
        }
        let Some(live) = &mut self.live else {
            return false;
        };
        live.last_used = Instant::now();
        let name = name.to_string();
        guarded(
            &live.ctx,
            &live.deadline,
            &live.timed_out,
            self.limits.time,
            self.limits.memory,
            move |ctx| {
                let check: Function = ctx
                    .globals()
                    .get("__needle_defines")
                    .map_err(|e| e.to_string())?;
                check.call::<_, bool>((name,)).catch(ctx).map_err(describe)
            },
        )
        .unwrap_or(false)
    }

    /// Call `name` with these arguments; null when the script has no such function. A call
    /// stopped by a limit drops the context (the next call starts it afresh).
    pub fn call(&mut self, name: &str, args: &[Value]) -> Result<Value, String> {
        self.start()?;
        if !self.defines(name) {
            return Ok(Value::Null);
        }
        let Some(live) = &mut self.live else {
            return Ok(Value::Null);
        };
        live.last_used = Instant::now();
        let (function, json) = (name.to_string(), Value::from(args.to_vec()).to_string());
        let result = guarded(
            &live.ctx,
            &live.deadline,
            &live.timed_out,
            self.limits.time,
            self.limits.memory,
            move |ctx| {
                let call: Function = ctx
                    .globals()
                    .get("__needle_call")
                    .map_err(|e| e.to_string())?;
                let value: rquickjs::Value =
                    call.call((function, json)).catch(ctx).map_err(describe)?;
                to_json(ctx, value)
            },
        );
        match result {
            Ok(value) => Ok(value),
            Err(Failure::Limit(why)) => {
                self.live = None;
                Err(format!("{name}: {why}"))
            }
            Err(Failure::Error(why)) => Err(why),
        }
    }

    /// Drop the context when it has rested for [`IDLE`] by `now`. Returns whether it did.
    pub fn rest(&mut self, now: Instant) -> bool {
        if self
            .live
            .as_ref()
            .is_some_and(|live| now.saturating_duration_since(live.last_used) >= IDLE)
        {
            self.live = None;
            return true;
        }
        false
    }

    /// Memory the context uses now, in bytes (0 when it is not running).
    #[cfg(test)]
    fn memory_used(&self) -> i64 {
        self.live
            .as_ref()
            .map_or(0, |live| live._rt.memory_usage().memory_used_size)
    }
}

/// Heavy work: run `code` in a second, short-lived context of at most [`HEAVY_MEMORY`] for at
/// most [`HEAVY_TIME`], with `input` as the global `input` and no host functions. Its value
/// (the last expression, or what a promise gives) comes back as JSON. The context is closed
/// at once. Refused on a device under [`HEAVY_DEVICE_MIN`].
pub fn run_heavy(plugin: &str, code: &str, input: &Value) -> Result<Value, String> {
    heavy_allowed().map_err(|why| format!("{plugin} cannot do its heavy work: {why}"))?;
    let limits = Limits {
        memory: HEAVY_MEMORY,
        stack: STACK,
        time: HEAVY_TIME,
    };
    run_bare(code, input, limits).map_err(|why| format!("{plugin}'s heavy work: {why}"))
}

/// Run `code` in a context of its own with these limits and no host functions.
fn run_bare(code: &str, input: &Value, limits: Limits) -> Result<Value, String> {
    let (rt, deadline, timed_out) = new_runtime(limits)?;
    let ctx = Context::full(&rt).map_err(|e| format!("JavaScript could not start: {e}"))?;
    let (code, input) = (code.to_string(), input.to_string());
    let out = guarded(
        &ctx,
        &deadline,
        &timed_out,
        limits.time,
        limits.memory,
        move |ctx| {
            let input = ctx.json_parse(input).catch(ctx).map_err(describe)?;
            ctx.globals()
                .set("input", input)
                .map_err(|e| e.to_string())?;
            let value: rquickjs::Value = ctx.eval(code).catch(ctx).map_err(describe)?;
            to_json(ctx, value)
        },
    );
    drop(ctx);
    drop(rt);
    out.map_err(|f| match f {
        Failure::Limit(why) | Failure::Error(why) => why,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{database::Library, plugins::Manifest};
    use serde_json::json;
    use std::sync::Mutex;

    /// Run `test` on a thread with the plugin thread's stack, as plugins run.
    pub(crate) fn on_plugin_thread(test: impl FnOnce() + Send + 'static) {
        std::thread::Builder::new()
            .stack_size(THREAD_STACK)
            .spawn(test)
            .unwrap()
            .join()
            .unwrap();
    }

    fn host(dir: &std::path::Path, heavy: bool) -> (Arc<HostApi>, Arc<Mutex<Vec<String>>>) {
        let library = Library::open(dir).unwrap();
        let manifest = Manifest {
            id: "js-test".into(),
            name: "JS test".into(),
            version: "1".into(),
            description: String::new(),
            author: String::new(),
            entry: "main.js".into(),
            permissions: [crate::plugins::Permission::Files].into(),
            opens: vec![],
            heavy,
            mark: None,
            web_sign_in: None,
        };
        let said: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = said.clone();
        let api = HostApi::new(
            &manifest,
            dir,
            library,
            Arc::new(move |action| {
                if let crate::plugins::HostAction::Notify(text) = action {
                    sink.lock().unwrap().push(text);
                }
            }),
            Arc::default(),
            true,
        );
        (Arc::new(api), said)
    }

    const SCRIPT: &str = r#"
        let calls = 0;
        const parsed = JSON.parse('{"big": [1, 2, 3]}');
        function count() { calls += 1; return calls; }
        const add = (a, b) => a + b;
        function hello(name) { notify("hello " + name); return { name, n: parsed.big.length }; }
        function spin() { for (;;) {} }
        function grow() { const a = []; for (;;) a.push(new Array(100000).fill(1)); }
        function deep(n) { return deep(n + 1) + 1; }
        function nope() { write_file("../x", "y"); }
        function later() { return Promise.resolve(41).then(x => x + 1); }
        function keep() { cache_set("k", { v: 1 }, 60); return cache_get("k"); }
    "#;

    #[test]
    fn calls_keep_their_context_and_reach_the_host() {
        on_plugin_thread(|| {
            let dir = tempfile::tempdir().unwrap();
            let (api, said) = host(dir.path(), false);
            let mut plugin = JsPlugin::new(api, "main.js", SCRIPT.into());
            assert_eq!(plugin.call("count", &[]).unwrap(), json!(1));
            assert_eq!(
                plugin.call("count", &[]).unwrap(),
                json!(2),
                "the context stays"
            );
            assert_eq!(plugin.call("add", &[json!(2), json!(3)]).unwrap(), json!(5));
            assert_eq!(
                plugin.call("hello", &[json!("you")]).unwrap(),
                json!({ "name": "you", "n": 3 })
            );
            assert_eq!(said.lock().unwrap().as_slice(), ["JS test: hello you"]);
            assert_eq!(plugin.call("missing", &[]).unwrap(), Value::Null);
            assert!(plugin.defines("add") && !plugin.defines("missing"));
            assert_eq!(plugin.call("later", &[]).unwrap(), json!(42));
            assert_eq!(plugin.call("keep", &[]).unwrap(), json!({ "v": 1 }));
            // The same checks as Rhai: files stay inside the plugin's folder.
            let error = plugin.call("nope", &[]).unwrap_err();
            assert!(error.contains("inside their own folder"), "{error}");
            // Rest: the context goes after ten minutes, and starts again (afresh) when called.
            assert!(!plugin.rest(Instant::now() + IDLE / 2));
            assert!(plugin.rest(Instant::now() + IDLE + Duration::from_secs(1)));
            assert!(!plugin.is_live());
            assert_eq!(plugin.call("count", &[]).unwrap(), json!(1));
        });
    }

    #[test]
    fn limits_stop_the_plugin_and_the_host_stays_healthy() {
        on_plugin_thread(|| {
            let dir = tempfile::tempdir().unwrap();
            let (api, _) = host(dir.path(), false);
            // The time limit itself, shortened so the test is quick (the same mechanism as
            // the real 5 s).
            let limits = Limits {
                time: Duration::from_millis(300),
                ..Limits::default()
            };
            let mut plugin = JsPlugin::with_limits(api.clone(), "main.js", SCRIPT.into(), limits);
            let started = Instant::now();
            let error = plugin.call("spin", &[]).unwrap_err();
            assert!(error.contains("more than 0.3 seconds"), "{error}");
            assert!(started.elapsed() < Duration::from_secs(3));
            assert_eq!(
                plugin.call("count", &[]).unwrap(),
                json!(1),
                "healthy again"
            );

            // Memory and stack with the real limits.
            let mut plugin = JsPlugin::new(api, "main.js", SCRIPT.into());
            let error = plugin.call("grow", &[]).unwrap_err();
            assert!(error.contains("more than 64 MB"), "{error}");
            assert!(!plugin.is_live(), "the context was dropped");
            assert_eq!(plugin.call("count", &[]).unwrap(), json!(1));
            assert!(plugin.memory_used() < 8 * MB as i64);
            let error = plugin.call("deep", &[json!(0)]).unwrap_err();
            assert!(error.contains("too deeply"), "{error}");
            assert_eq!(plugin.call("add", &[json!(1), json!(1)]).unwrap(), json!(2));
            // A script that never finishes loading is stopped too.
            let mut stuck =
                JsPlugin::with_limits(plugin.api.clone(), "main.js", "for (;;) {}".into(), limits);
            assert!(stuck.start().unwrap_err().contains("could not start"));
        });
    }

    #[test]
    fn heavy_work_has_its_own_short_lived_context() {
        on_plugin_thread(|| {
            let dir = tempfile::tempdir().unwrap();
            let script = r#"function solve(x) { return run_heavy("input.n * 2", { n: x }); }
                            function hog() { return run_heavy("const a = []; for (let i = 0; i < 250; i++) a.push(new Array(25000).fill(i)); a.length", {}); }"#;
            // Without heavy = true it is refused.
            let (api, _) = host(dir.path(), false);
            let mut plain = JsPlugin::new(api, "main.js", script.into());
            let error = plain.call("solve", &[json!(4)]).unwrap_err();
            assert!(error.contains("did not ask for heavy work"), "{error}");
            let (api, _) = host(dir.path(), true);
            let mut heavy = JsPlugin::new(api, "main.js", script.into());
            set_device_memory(2 << 30);
            let error = heavy.call("solve", &[json!(4)]).unwrap_err();
            assert!(error.contains("at least 3 GB"), "{error}");
            set_device_memory(8 << 30);
            assert_eq!(heavy.call("solve", &[json!(4)]).unwrap(), json!(8));
            // More than the plugin's own 64 MB fits in the heavy context (about 100 MB here).
            assert_eq!(heavy.call("hog", &[]).unwrap(), json!(250));
            assert!(
                heavy.memory_used() < 16 * MB as i64,
                "the heavy context is gone"
            );
            // And its own limit holds.
            let error = run_bare(
                "const a = []; for (;;) a.push(new Array(100000).fill(1));",
                &json!({}),
                Limits {
                    memory: 32 * MB,
                    stack: STACK,
                    time: HEAVY_TIME,
                },
            )
            .unwrap_err();
            assert!(error.contains("more than 32 MB"), "{error}");
            set_device_memory(0);
        });
    }

    /// `http_requests`: four requests to a slow server (300 ms each) take about the time of
    /// one, the answers come in the same order, each counts in the budget, and one that cannot
    /// go gives its error in its place.
    #[test]
    fn requests_side_by_side() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut stream = stream;
                    loop {
                        let mut first = String::new();
                        if reader.read_line(&mut first).unwrap_or(0) == 0 {
                            return;
                        }
                        let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
                        let mut line = String::new();
                        while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
                            line.clear();
                        }
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        let answer = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{path}",
                            path.len()
                        );
                        if stream.write_all(answer.as_bytes()).is_err() {
                            return;
                        }
                    }
                });
            }
        });
        on_plugin_thread(move || {
            let dir = tempfile::tempdir().unwrap();
            let library = Library::open(dir.path()).unwrap();
            let manifest = Manifest {
                id: "js-together-test".into(),
                name: "JS together test".into(),
                version: "1".into(),
                description: String::new(),
                author: String::new(),
                entry: "main.js".into(),
                permissions: [crate::plugins::Permission::Network].into(),
                opens: vec![],
                heavy: false,
                mark: None,
                web_sign_in: None,
            };
            let api = Arc::new(HostApi::new(
                &manifest,
                dir.path(),
                library,
                Arc::new(|_| {}),
                Arc::default(),
                true,
            ));
            let script = r#"
                function four(base) {
                    return http_requests(["/a", "/b", "/c", "/d"].map((p) => ({ url: base + p })));
                }
                function one_bad(base) {
                    return http_requests([{ url: "file:///etc/hosts" }, { url: base + "/e" }]);
                }
            "#;
            let mut plugin = JsPlugin::new(api, "main.js", script.into());
            let began = std::time::Instant::now();
            let answers = plugin.call("four", &[json!(base)]).unwrap();
            let took = began.elapsed();
            let bodies: Vec<&str> = answers
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a["body"].as_str().unwrap_or_else(|| panic!("{answers}")))
                .collect();
            assert_eq!(bodies, ["/a", "/b", "/c", "/d"], "in the same order");
            assert!(
                took < std::time::Duration::from_millis(800),
                "side by side: {took:?} (one after another: 1.2 s)"
            );
            let answers = plugin.call("one_bad", &[json!(base)]).unwrap();
            assert!(answers[0]["error"].as_str().is_some(), "{answers}");
            assert_eq!(answers[1]["body"], "/e");
        });
    }
}
