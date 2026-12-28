//! The JS host: one QuickJS runtime + context per extension.
//!
//! Calls never hold the runtime lock while waiting: a call starts the JS
//! function inside a short `with`, then waits on a channel that JS settles.
//! A background task (`drive`) runs JS jobs and the Rust futures JS spawned
//! (HTTP, timers), so several calls into one extension can interleave.

mod alloc;
mod natives;

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use rquickjs::{AsyncContext, AsyncRuntime, CatchResultExt, CaughtError, Ctx, Function, Object};
use tokio::sync::{mpsc, oneshot};

use self::alloc::{Budget, LimitedAllocator};
use crate::{
    Error, Result,
    net::{DEFAULT_USER_AGENT, HttpClient, HttpResponse, RateLimiter},
    state::StateStore,
};

const ENV_JS: &str = include_str!("env.js");

#[derive(Debug, Clone)]
pub struct HostConfig {
    /// Heap limit for the extension's runtime. Exceeding it fails the call
    /// with an "out of memory" [`Error::Engine`].
    pub memory_limit: usize,
    /// QuickJS stack limit. Must stay below the thread stack size.
    pub max_stack_size: usize,
    /// Wall-clock limit for one call into the extension (`search`, `chapters`, …).
    pub call_timeout: Duration,
    /// Longest stretch of JS running without returning to the host before it
    /// is interrupted (catches infinite loops).
    pub cpu_limit: Duration,
    pub user_agent: String,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            memory_limit: 512 * 1024 * 1024,
            max_stack_size: 1024 * 1024,
            call_timeout: Duration::from_secs(90),
            cpu_limit: Duration::from_secs(30),
            user_agent: DEFAULT_USER_AGENT.to_owned(),
        }
    }
}

/// Error returned by JS, as `{ name, message, stack }`.
#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct JsError {
    #[serde(default)]
    pub name: Option<String>,
    pub message: String,
    #[serde(default)]
    pub stack: Option<String>,
    /// 0.9: the request to open for a `CloudflareError`.
    #[serde(default)]
    pub cloudflare: Option<serde_json::Value>,
}

struct Pending {
    settle: oneshot::Sender<std::result::Result<String, String>>,
    emit: Option<mpsc::UnboundedSender<String>>,
}

#[derive(Debug, Clone)]
pub(crate) struct ManagerSlot {
    pub limiter: Arc<RateLimiter>,
    pub timeout: Duration,
}

/// State shared between the host and its native JS functions.
pub(crate) struct Shared {
    pub source_id: String,
    pub http: Arc<dyn HttpClient>,
    pub state: Arc<dyn StateStore>,
    pub user_agent: Mutex<String>,
    pub managers: Mutex<Vec<ManagerSlot>>,
    pending: Mutex<HashMap<u64, Pending>>,
    next_call: AtomicU64,
    /// Instant (as ms since `epoch`) of the last return to the host.
    last_progress: AtomicU64,
    /// Number of active calls; the interrupt check only applies while > 0.
    active_calls: AtomicU64,
    epoch: Instant,
    /// Increments on every Cloudflare challenge seen; with the URL of the last one.
    pub cf_seen: Mutex<(u64, Option<String>)>,
    interrupted: AtomicBool,
    budget: Arc<Budget>,
}

impl Shared {
    pub(crate) fn progress(&self) {
        let ms = self.epoch.elapsed().as_millis() as u64;
        self.last_progress.store(ms, Ordering::Relaxed);
    }

    fn settle(&self, call_id: u64, ok: bool, json: String) {
        self.progress();
        if let Some(p) = self.pending.lock().unwrap().remove(&call_id) {
            let _ = p.settle.send(if ok { Ok(json) } else { Err(json) });
        }
    }

    fn emit(&self, call_id: u64, json: String) {
        self.progress();
        if let Some(Some(tx)) = self
            .pending
            .lock()
            .unwrap()
            .get(&call_id)
            .map(|p| p.emit.clone())
        {
            let _ = tx.send(json);
        }
    }

    fn fail_all_pending(&self, message: &str) {
        let pending: Vec<_> = self.pending.lock().unwrap().drain().collect();
        let json = serde_json::json!({ "name": "InternalError", "message": message }).to_string();
        for (_, p) in pending {
            let _ = p.settle.send(Err(json.clone()));
        }
    }

    fn out_of_memory(&self, what: &str) -> Error {
        Error::Engine(format!(
            "{what} ran out of memory (limit {} MiB)",
            self.budget.limit() >> 20
        ))
    }

    pub(crate) fn note_cloudflare(&self, url: &str) {
        let mut cf = self.cf_seen.lock().unwrap();
        cf.0 += 1;
        cf.1 = Some(url.to_owned());
    }
}

/// A running JS context for one extension.
pub struct JsHost {
    runtime: AsyncRuntime,
    context: AsyncContext,
    shared: Arc<Shared>,
    config: HostConfig,
    driver: tokio::task::JoinHandle<()>,
}

impl Drop for JsHost {
    fn drop(&mut self) {
        self.driver.abort();
    }
}

/// Result of a call into JS.
pub(crate) struct CallOutput {
    pub result: std::result::Result<String, JsError>,
    /// Set when a Cloudflare challenge was seen while the call ran.
    pub cloudflare: Option<String>,
}

impl JsHost {
    pub async fn new(
        source_id: impl Into<String>,
        config: HostConfig,
        http: Arc<dyn HttpClient>,
        state: Arc<dyn StateStore>,
    ) -> Result<Self> {
        let budget = Budget::new(config.memory_limit);
        let runtime = AsyncRuntime::new_with_alloc(LimitedAllocator(budget.clone()))?;
        runtime.set_max_stack_size(config.max_stack_size).await;

        let shared = Arc::new(Shared {
            source_id: source_id.into(),
            http,
            state,
            user_agent: Mutex::new(config.user_agent.clone()),
            managers: Mutex::default(),
            pending: Mutex::default(),
            next_call: AtomicU64::new(1),
            last_progress: AtomicU64::new(0),
            active_calls: AtomicU64::new(0),
            epoch: Instant::now(),
            cf_seen: Mutex::new((0, None)),
            interrupted: AtomicBool::new(false),
            budget,
        });

        {
            let shared = shared.clone();
            let limit = config.cpu_limit.as_millis() as u64;
            runtime
                .set_interrupt_handler(Some(Box::new(move || {
                    if shared.active_calls.load(Ordering::Relaxed) == 0 {
                        return false;
                    }
                    let now = shared.epoch.elapsed().as_millis() as u64;
                    let stuck =
                        now.saturating_sub(shared.last_progress.load(Ordering::Relaxed)) > limit;
                    if stuck {
                        shared.interrupted.store(true, Ordering::Relaxed);
                    }
                    stuck
                })))
                .await;
        }

        let context = AsyncContext::full(&runtime).await?;
        let s = shared.clone();
        context
            .with(move |ctx| -> Result<()> {
                natives::install_env(&ctx, &s)?;
                eval_script(&ctx, "screentone:env.js", ENV_JS)?;
                natives::install_extension_hooks(&ctx, &s)?;
                install_call_hooks(&ctx, &s)?;
                Ok(())
            })
            .await?;

        let driver = {
            let runtime = runtime.clone();
            let shared = shared.clone();
            tokio::spawn(async move {
                let mut drive = std::pin::pin!(runtime.drive());
                let mut refusals_seen = shared.budget.refusals();
                loop {
                    match drive.as_mut().await {
                        Ok(()) => break,
                        Err(e) => {
                            let refusals = shared.budget.refusals();
                            let oom = refusals != refusals_seen;
                            refusals_seen = refusals;
                            if oom {
                                // A job died for lack of memory, possibly before it
                                // could settle its call. Don't leave calls waiting
                                // for their timeout.
                                tracing::warn!(source = %shared.source_id, "extension ran out of memory");
                                shared.fail_all_pending("the extension ran out of memory");
                            } else if shared.interrupted.swap(false, Ordering::Relaxed) {
                                // An interrupt is uncatchable, so the job that spun
                                // can't settle its call. We can't tell which call
                                // it belonged to; fail every pending one.
                                tracing::warn!(source = %shared.source_id, "interrupted a script that ran too long");
                                shared
                                    .fail_all_pending("the extension ran too long and was stopped");
                            } else {
                                tracing::warn!(source = %shared.source_id, "uncaught error in extension job: {e:?}");
                            }
                        }
                    }
                }
            })
        };

        Ok(Self {
            runtime,
            context,
            shared,
            config,
            driver,
        })
    }

    pub fn source_id(&self) -> &str {
        &self.shared.source_id
    }

    pub fn set_user_agent(&self, user_agent: impl Into<String>) {
        *self.shared.user_agent.lock().unwrap() = user_agent.into();
    }

    pub async fn memory_usage(&self) -> i64 {
        self.runtime.memory_usage().await.memory_used_size
    }

    /// Evaluates a classic script at the top level (`this` is the global object).
    pub async fn eval(&self, name: &str, code: &str) -> Result<()> {
        let name = name.to_owned();
        let code = code.to_owned();
        self.with_progress(move |ctx| eval_script(&ctx, &name, &code))
            .await
    }

    /// Calls `globalThis[object][function](...args)` synchronously and returns
    /// its string result.
    pub(crate) async fn call_sync(
        &self,
        object: &'static str,
        function: &'static str,
        args: Vec<String>,
    ) -> Result<String> {
        self.with_progress(move |ctx| {
            let target: Object = ctx
                .globals()
                .get(object)
                .map_err(|e| engine_error(&ctx, e))?;
            let f: Function = target.get(function).map_err(|e| engine_error(&ctx, e))?;
            let mut a = rquickjs::function::Args::new(ctx.clone(), args.len());
            a.this(target).map_err(|e| engine_error(&ctx, e))?;
            for arg in args {
                a.push_arg(arg).map_err(|e| engine_error(&ctx, e))?;
            }
            f.call_arg::<String>(a)
                .catch(&ctx)
                .map_err(|e| caught(e, &self.shared))
        })
        .await
    }

    /// Starts `globalThis[object].call(callId, method, argsJson)` and waits for
    /// JS to settle it. `on_emit` receives anything JS emits for this call.
    pub(crate) async fn call_async(
        &self,
        object: &'static str,
        method: &str,
        args_json: String,
        mut on_emit: Option<&mut (dyn FnMut(String) + Send)>,
    ) -> Result<CallOutput> {
        let call_id = self.shared.next_call.fetch_add(1, Ordering::Relaxed);
        let (settle_tx, settle_rx) = oneshot::channel();
        let (emit_tx, mut emit_rx) = mpsc::unbounded_channel();
        self.shared.pending.lock().unwrap().insert(
            call_id,
            Pending {
                settle: settle_tx,
                emit: on_emit.is_some().then_some(emit_tx),
            },
        );
        let cf_before = self.shared.cf_seen.lock().unwrap().0;
        let refusals_before = self.shared.budget.refusals();

        let _active = ActiveCall::new(&self.shared);
        let method_owned = method.to_owned();
        let started = self
            .with_progress(move |ctx| {
                let target: Object = ctx
                    .globals()
                    .get(object)
                    .map_err(|e| engine_error(&ctx, e))?;
                let f: Function = target.get("call").map_err(|e| engine_error(&ctx, e))?;
                let mut a = rquickjs::function::Args::new(ctx.clone(), 3);
                a.this(target).map_err(|e| engine_error(&ctx, e))?;
                a.push_arg(call_id as f64)
                    .map_err(|e| engine_error(&ctx, e))?;
                a.push_arg(method_owned)
                    .map_err(|e| engine_error(&ctx, e))?;
                a.push_arg(args_json).map_err(|e| engine_error(&ctx, e))?;
                f.call_arg::<()>(a)
                    .catch(&ctx)
                    .map_err(|e| caught(e, &self.shared))?;
                // Wake the driver so the promise jobs queued above run.
                ctx.spawn(async {});
                Ok(())
            })
            .await;
        if let Err(e) = started {
            self.shared.pending.lock().unwrap().remove(&call_id);
            return Err(e);
        }

        let wait = async {
            let mut settle_rx = settle_rx;
            loop {
                tokio::select! {
                    biased;
                    Some(json) = emit_rx.recv() => {
                        if let Some(f) = on_emit.as_deref_mut() { f(json) }
                    }
                    settled = &mut settle_rx => {
                        while let Ok(json) = emit_rx.try_recv() {
                            if let Some(f) = on_emit.as_deref_mut() { f(json) }
                        }
                        return settled;
                    }
                }
            }
        };
        let settled = match tokio::time::timeout(self.config.call_timeout, wait).await {
            Ok(s) => s,
            Err(_) => {
                self.shared.pending.lock().unwrap().remove(&call_id);
                return Err(Error::Timeout {
                    what: format!("{}.{method}", self.shared.source_id),
                    after: self.config.call_timeout,
                });
            }
        };
        let settled = settled.map_err(|_| {
            if self.shared.interrupted.swap(false, Ordering::Relaxed) {
                Error::Engine(format!(
                    "{}.{method} was interrupted after running too long",
                    self.shared.source_id
                ))
            } else {
                Error::Engine(format!(
                    "{}.{method} was dropped before it finished",
                    self.shared.source_id
                ))
            }
        })?;

        let cf = self.shared.cf_seen.lock().unwrap().clone();
        let cloudflare = (cf.0 != cf_before).then(|| cf.1.unwrap_or_default());
        if settled.is_err() && self.shared.budget.refusals() != refusals_before {
            // Whatever JS threw (often `null`), the cause was the heap limit.
            self.runtime.run_gc().await;
            return Err(self
                .shared
                .out_of_memory(&format!("{}.{method}", self.shared.source_id)));
        }
        let result = match settled {
            Ok(json) => Ok(json),
            Err(json) => Err(serde_json::from_str(&json).unwrap_or(JsError {
                name: None,
                message: json,
                stack: None,
                cloudflare: None,
            })),
        };
        Ok(CallOutput { result, cloudflare })
    }

    /// Fetches an image request the shim prepared (see `natives::image_request`).
    /// Images skip the manager's rate limit (a chapter's pages are requested
    /// together, from a CDN) but use its timeout. Any HTTP status is returned;
    /// a Cloudflare challenge is an error.
    pub(crate) async fn fetch_image(
        &self,
        manager: Option<usize>,
        request_json: &str,
    ) -> Result<HttpResponse> {
        let ua = self.shared.user_agent.lock().unwrap().clone();
        let request = natives::image_request(request_json, &ua).map_err(|e| Error::Protocol {
            method: "__prepareImage".into(),
            detail: e,
        })?;
        let timeout = manager
            .and_then(|m| {
                self.shared
                    .managers
                    .lock()
                    .unwrap()
                    .get(m)
                    .map(|s| s.timeout)
            })
            .unwrap_or(Duration::from_secs(30));
        let mut attempt = 0;
        let response = loop {
            match self.shared.http.execute(request.clone(), timeout).await {
                Ok(r) => break r,
                Err(e) if e.is_retryable() && attempt < 1 => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
                Err(e) => return Err(e.into()),
            }
        };
        if response.is_cloudflare_challenge() {
            self.shared.note_cloudflare(&request.url);
            return Err(Error::Cloudflare {
                url: request.url,
                message: "the image host answered with a Cloudflare challenge".into(),
            });
        }
        Ok(response)
    }

    async fn with_progress<F, R>(&self, f: F) -> Result<R>
    where
        F: for<'js> FnOnce(Ctx<'js>) -> Result<R> + Send,
        R: Send,
    {
        self.shared.progress();
        let refusals_before = self.shared.budget.refusals();
        let _active = ActiveCall::new(&self.shared);
        let r = self.context.with(f).await;
        if self.shared.interrupted.swap(false, Ordering::Relaxed) {
            return Err(Error::Engine(format!(
                "{}: script was interrupted after running too long",
                self.shared.source_id
            )));
        }
        if r.is_err() && self.shared.budget.refusals() != refusals_before {
            self.runtime.run_gc().await;
            return Err(self.shared.out_of_memory(&self.shared.source_id));
        }
        r
    }
}

struct ActiveCall<'a>(&'a Shared);

impl<'a> ActiveCall<'a> {
    fn new(shared: &'a Shared) -> Self {
        shared.active_calls.fetch_add(1, Ordering::Relaxed);
        shared.progress();
        Self(shared)
    }
}

impl Drop for ActiveCall<'_> {
    fn drop(&mut self) {
        self.0.active_calls.fetch_sub(1, Ordering::Relaxed);
    }
}

fn install_call_hooks(ctx: &Ctx<'_>, shared: &Arc<Shared>) -> Result<()> {
    let g = ctx.globals();
    let s = shared.clone();
    g.set(
        "__st_settle",
        Function::new(ctx.clone(), move |call_id: f64, ok: bool, json: String| {
            s.settle(call_id as u64, ok, json)
        })?,
    )?;
    let s = shared.clone();
    g.set(
        "__st_emit",
        Function::new(ctx.clone(), move |call_id: f64, json: String| {
            s.emit(call_id as u64, json)
        })?,
    )?;
    Ok(())
}

fn eval_script(ctx: &Ctx<'_>, name: &str, code: &str) -> Result<()> {
    let mut options = rquickjs::context::EvalOptions::default();
    options.global = true;
    options.strict = false;
    options.filename = Some(name.to_owned());
    ctx.eval_with_options::<(), _>(code, options)
        .catch(ctx)
        .map_err(|e| Error::Load(format!("{name}: {}", describe_caught(e))))
}

fn engine_error(ctx: &Ctx<'_>, e: rquickjs::Error) -> Error {
    if e.is_exception() {
        Error::Engine(describe_caught(CaughtError::from_error(ctx, e)))
    } else {
        Error::Engine(e.to_string())
    }
}

fn caught(e: CaughtError<'_>, shared: &Shared) -> Error {
    if shared.interrupted.swap(false, Ordering::Relaxed) {
        return Error::Engine(format!(
            "{}: script was interrupted after running too long",
            shared.source_id
        ));
    }
    Error::Engine(describe_caught(e))
}

fn describe_caught(e: CaughtError<'_>) -> String {
    match e {
        CaughtError::Exception(ex) => {
            let msg = ex.message().unwrap_or_default();
            match ex.stack() {
                Some(stack) if !stack.is_empty() => format!("{msg}\n{stack}"),
                _ => msg,
            }
        }
        CaughtError::Value(v) => format!("thrown value: {v:?}"),
        CaughtError::Error(e) => e.to_string(),
    }
}
