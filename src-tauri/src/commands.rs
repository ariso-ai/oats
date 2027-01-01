use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};
use tauri_plugin_store::StoreExt;
use url::Url;

const APP_USER_AGENT: &str = "ArisoDesktop/0.2.1";

// Tauri's window lookup and construction are separate operations. These locks
// make each singleton's check-and-build boundary atomic when native menu,
// tray, and webview requests arrive together.
static SETTINGS_WINDOW_CREATION: std::sync::Mutex<()> = std::sync::Mutex::new(());
static LIBRARY_WINDOW_CREATION: std::sync::Mutex<()> = std::sync::Mutex::new(());
// Serializes each temporary z-order presentation of the Meetings window with
// its deferred cleanup. The generation lets a cleanup detect that a newer
// presentation superseded it, while the mutex prevents either side from
// changing the topmost state between that validation and the corresponding
// window calls.
static LIBRARY_PRESENTATION_GENERATION: std::sync::Mutex<u64> = std::sync::Mutex::new(0);

pub(crate) fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(APP_USER_AGENT)
        .build()
        .expect("failed to build HTTP client")
}

#[cfg(all(feature = "prod-api", feature = "dev-api"))]
compile_error!("Features `prod-api` and `dev-api` are mutually exclusive");

#[cfg(feature = "prod-api")]
const DEFAULT_API_BASE_URL: &str = "https://api.ari.ariso.ai";
#[cfg(feature = "dev-api")]
const DEFAULT_API_BASE_URL: &str = "https://api-dev.ari.ariso.ai";
#[cfg(not(any(feature = "prod-api", feature = "dev-api")))]
const DEFAULT_API_BASE_URL: &str = "http://localhost:4000";

// Public Pusher client key. dev-api and local both use the dev key, so this
// gates on prod-api only (unlike WEB_APP_BASE_URL's three-way split).
#[cfg(feature = "prod-api")]
pub(crate) const PUSHER_KEY: &str = "ec77b8bc7dc9ff463c13";
#[cfg(not(feature = "prod-api"))]
pub(crate) const PUSHER_KEY: &str = "39d990870841a6b478cc";

pub(crate) const PUSHER_CLUSTER: &str = "us2";

// Public Sentry DSN for opt-in diagnostics (`diagnosticsEnabled` in
// settings.json). A DSN is not a secret — it only grants event ingestion.
// Only prod-api builds ship one so dev/local runs never pollute the project;
// see `sentry_dsn()` for the development escape hatch.
// The DSN belongs to the `oats` project (platform: JavaScript → Vue); both the
// macOS and Windows builds report to it and are told apart by the `os` tag.
#[cfg(feature = "prod-api")]
const DEFAULT_SENTRY_DSN: &str = "https://ee14ea66d04a590f3b4375c1ef651e36@o4510868247216128.ingest.us.sentry.io/4511831828856832";
// Dev builds stay silent unless ARISO_DESKTOP_SENTRY_DSN points somewhere.
#[cfg(not(feature = "prod-api"))]
const DEFAULT_SENTRY_DSN: &str = "";

/// Production builds report to the baked DSN only. Like `api_base_url`, the
/// endpoint is fixed inside the signed app so it cannot be redirected.
#[cfg(feature = "prod-api")]
pub(crate) fn sentry_dsn() -> String {
    DEFAULT_SENTRY_DSN.to_string()
}

/// Development builds default to an empty DSN (diagnostics stay a no-op) but
/// allow pointing at a scratch Sentry project while working on instrumentation.
#[cfg(not(feature = "prod-api"))]
pub(crate) fn sentry_dsn() -> String {
    std::env::var("ARISO_DESKTOP_SENTRY_DSN")
        .ok()
        .filter(|dsn| !dsn.trim().is_empty())
        .map(|dsn| dsn.trim().to_string())
        .unwrap_or_else(|| DEFAULT_SENTRY_DSN.to_string())
}

#[cfg(feature = "prod-api")]
const DEFAULT_WEB_APP_BASE_URL: &str = "https://web.ari.ariso.ai";
#[cfg(feature = "dev-api")]
const DEFAULT_WEB_APP_BASE_URL: &str = "https://web-dev.ari.ariso.ai";
#[cfg(not(any(feature = "prod-api", feature = "dev-api")))]
const DEFAULT_WEB_APP_BASE_URL: &str = "http://localhost:5173";

/// Resolve the production API origin from the baked binary constant. Production
/// builds intentionally ignore environment overrides so deployment endpoints
/// cannot be changed outside the signed app.
#[cfg(feature = "prod-api")]
pub(crate) fn api_base_url() -> String {
    DEFAULT_API_BASE_URL.to_string()
}

/// Resolve the API origin used by desktop-native HTTP calls in development.
/// Non-production launchers can point the app at an isolated Agents dev stack.
#[cfg(not(feature = "prod-api"))]
pub(crate) fn api_base_url() -> String {
    std::env::var("ARISO_DESKTOP_API_BASE_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_API_BASE_URL.to_string())
        .trim_end_matches('/')
        .to_string()
}

/// Resolve the production web origin from the baked binary constant. Production
/// builds intentionally ignore environment overrides to keep deep links fixed.
#[cfg(feature = "prod-api")]
pub(crate) fn web_app_base_url() -> String {
    DEFAULT_WEB_APP_BASE_URL.to_string()
}

/// Resolve the browser-facing web origin used for deep links in development.
/// Keeping this separate from the API origin matches the Agents dev.sh Caddy /api routing.
#[cfg(not(feature = "prod-api"))]
pub(crate) fn web_app_base_url() -> String {
    std::env::var("ARISO_DESKTOP_WEB_APP_BASE_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_WEB_APP_BASE_URL.to_string())
        .trim_end_matches('/')
        .to_string()
}

const STORE_PATH: &str = "session.json";
const SESSION_KEY: &str = "session_token";
/// The organization the stored token belongs to. Absent until learned.
const SESSION_ORG_KEY: &str = "organization_id";
const SETTINGS_PATH: &str = "settings.json";

/// Read the active runtime backend ("ariso" | "local"); unset means "ariso". A
/// store that can't be opened means "local": not knowing the user's choice is
/// no permission to upload.
pub(crate) fn active_backend(app: &tauri::AppHandle) -> String {
    let Ok(store) = app.store(SETTINGS_PATH) else {
        return "local".to_string();
    };
    store
        .get("backend")
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| "ariso".to_string())
}

/// Whether both on-device models are downloaded for the Local backend. Resolves
/// the models root; treats an unresolvable root as "not ready" so recording is
/// gated rather than crashing.
pub(crate) fn local_models_ready() -> bool {
    match crate::storage::ariso_root() {
        Ok(root) => crate::model_manager::local_models_ready(&root),
        Err(_) => false,
    }
}

/// Emit `tray://show-model-prompt` so the (pre-created, always-mounted) Settings
/// window auto-starts any missing on-device model download in the background.
/// Safe to call on every local recording attempt while a model is missing: the
/// per-target download guards in `model_manager.rs` de-dupe a download already
/// in flight. Deliberately does not open/focus Settings — recording itself is
/// never blocked on model state.
pub(crate) fn request_local_model_downloads(app: &tauri::AppHandle) {
    let _ = app.emit("tray://show-model-prompt", ());
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SignInResult {
    pub success: Option<bool>,
    #[serde(rename = "sessionToken")]
    pub session_token: Option<String>,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct SessionResult {
    #[serde(rename = "sessionToken")]
    pub session_token: String,
}

#[derive(Serialize, Deserialize)]
pub struct ApiResponse {
    pub status: u16,
    pub data: serde_json::Value,
}

#[derive(Deserialize)]
struct PrepareStateResponse {
    #[serde(rename = "redirectUrl")]
    redirect_url: String,
}

pub(crate) fn get_session_token(app: &tauri::AppHandle) -> Option<String> {
    let store = app.store(STORE_PATH).ok()?;
    store
        .get(SESSION_KEY)
        .and_then(|v| v.as_str().map(String::from))
}

/// Validate the stored session against the API. Clears the stored token
/// if the server reports it as invalid so subsequent checks return false
/// and the UI can prompt the user to sign in again.
pub async fn is_session_valid(app: &tauri::AppHandle) -> bool {
    let token = match get_session_token(app) {
        Some(t) if !t.is_empty() => t,
        _ => return false,
    };

    let client = http_client();
    let response = match client
        .get(format!("{}/auth/session", api_base_url()))
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(CONTENT_TYPE, "application/json")
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => return false,
    };

    if response.status().is_success() {
        return true;
    }

    let _ = clear_session_token(app);
    false
}

/// Broadcast to every window whenever the stored session changes. Carries no
/// payload: the token stays scoped to the webview that signed in, so listeners
/// re-read state through `check_session`.
pub(crate) const AUTH_CHANGED_EVENT: &str = "auth://changed";

// Both writers go through here. The tray's idle menu offers sign-in only while
// no session is stored, and every window's account UI follows the session too.
// The token also changes from native code (a server rejection clears it) that
// no window hears about otherwise.
fn on_session_changed(app: &tauri::AppHandle) {
    crate::tray::refresh(app, true);
    let _ = app.emit(AUTH_CHANGED_EVENT, ());
}

fn set_session_token(app: &tauri::AppHandle, token: &str) -> Result<(), String> {
    let store = app.store(STORE_PATH).map_err(|e| e.to_string())?;
    store.set(SESSION_KEY, serde_json::json!(token));
    // It described the previous session.
    store.delete(SESSION_ORG_KEY);
    on_session_changed(app);
    store.save().map_err(|e| e.to_string())
}

/// Store the session a workspace switch returned, with its organization.
pub(crate) fn replace_session(
    app: &tauri::AppHandle,
    token: &str,
    org_id: &str,
) -> Result<(), String> {
    let store = app.store(STORE_PATH).map_err(|e| e.to_string())?;
    let previous_token = store.get(SESSION_KEY);
    let previous_org = store.get(SESSION_ORG_KEY);
    store.set(SESSION_KEY, serde_json::json!(token));
    store.set(SESSION_ORG_KEY, serde_json::json!(org_id));
    if let Err(e) = store.save() {
        // A failed switch keeps the old session.
        match previous_token {
            Some(v) => store.set(SESSION_KEY, v),
            None => {
                store.delete(SESSION_KEY);
            }
        }
        match previous_org {
            Some(v) => store.set(SESSION_ORG_KEY, v),
            None => {
                store.delete(SESSION_ORG_KEY);
            }
        }
        return Err(e.to_string());
    }
    on_session_changed(app);
    Ok(())
}

pub(crate) fn get_session_org(app: &tauri::AppHandle) -> Option<String> {
    let store = app.store(STORE_PATH).ok()?;
    store
        .get(SESSION_ORG_KEY)
        .and_then(|v| v.as_str().map(String::from))
}

/// Learn the session's organization from an `/auth/me` response. `token` is the
/// one that request used: a response that outlived its session is ignored.
pub(crate) fn remember_session_org(app: &tauri::AppHandle, token: &str, me: &serde_json::Value) {
    let Some(org_id) = org_id_from_me(me) else {
        return;
    };
    if get_session_token(app).as_deref() != Some(token)
        || get_session_org(app).as_deref() == Some(org_id.as_str())
    {
        return;
    }
    if let Ok(store) = app.store(STORE_PATH) {
        store.set(SESSION_ORG_KEY, serde_json::json!(org_id));
        if let Err(e) = store.save() {
            eprintln!("Failed to save the session's organization: {e}");
        }
    }
}

pub(crate) fn org_id_from_me(me: &serde_json::Value) -> Option<String> {
    match me.get("org_id")? {
        serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// The `session_token` cookie from a response, if it set a non-empty one.
pub(crate) fn session_token_from_cookies(headers: &reqwest::header::HeaderMap) -> Option<String> {
    headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .filter_map(|cookie| cookie.strip_prefix("session_token="))
        .filter_map(|rest| rest.split(';').next())
        .filter(|token| !token.is_empty())
        .last()
        .map(String::from)
}

pub(crate) fn clear_session_token(app: &tauri::AppHandle) -> Result<(), String> {
    let store = app.store(STORE_PATH).map_err(|e| e.to_string())?;
    store.delete(SESSION_KEY);
    store.delete(SESSION_ORG_KEY);
    on_session_changed(app);
    store.save().map_err(|e| e.to_string())
}

/// Error string emitted when a pending browser sign-in is canceled. The
/// frontend treats this value as a silent cancel, not a failure to display.
pub(crate) const SIGN_IN_CANCELED: &str = "Sign-in canceled";

/// How long the loopback listener waits for the browser to deliver the
/// magic-link token before the flow fails with a retryable error.
const SIGN_IN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// Which browser flow owns the slot. Cancel must resolve the frontend promise
/// that is actually waiting, and the two flows listen on different events.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BrowserFlow {
    SignIn,
    CalendarConnect,
}

impl BrowserFlow {
    fn result_event(self) -> &'static str {
        match self {
            BrowserFlow::SignIn => "oauth-result",
            BrowserFlow::CalendarConnect => "calendar-connect-result",
        }
    }

    /// The loopback success page for this flow. Connect runs while the user is
    /// already signed in, so it must not claim a sign-in happened; it also
    /// stays neutral about the grant, because the browser hop reaches this page
    /// whether or not the user left Calendar ticked on the consent screen.
    fn callback_ok_response(self) -> &'static str {
        match self {
            BrowserFlow::SignIn => CALLBACK_SIGNED_IN_RESPONSE,
            BrowserFlow::CalendarConnect => CALLBACK_DONE_RESPONSE,
        }
    }
}

struct PendingSignIn {
    id: u64,
    flow: BrowserFlow,
    /// Label of the webview that started the attempt. Its results, and the
    /// silent cancel when it is canceled or superseded, go to this webview
    /// only: a sign-in result carries the session token.
    owner: String,
    handle: Option<tauri::async_runtime::JoinHandle<()>>,
}

static SIGN_IN_ATTEMPT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// At most one browser sign-in flow is pending at a time; starting a new one
/// (or canceling) aborts the previous listener task. The attempt is tracked
/// from the moment a sign-in command is invoked — before the prepare-state
/// request, not just once the loopback listener task exists — so a cancel
/// that arrives while prepare-state is in flight still has something to
/// cancel instead of being silently dropped.
static PENDING_SIGN_IN: std::sync::Mutex<Option<PendingSignIn>> = std::sync::Mutex::new(None);

fn abort_pending_handle(handle: tauri::async_runtime::JoinHandle<()>) {
    if !handle.inner().is_finished() {
        handle.abort();
    }
}

/// Register a new attempt owned by the webview labeled `owner` and take the
/// slot, aborting whatever attempt (with or without a listener task yet) was
/// previously in it. Returns the new attempt's id, checked at each subsequent
/// await via `sign_in_attempt_active`, and the superseded attempt's flow and
/// owner so the caller can tell that window it was canceled (see
/// `superseded_notice`).
fn begin_sign_in_attempt(flow: BrowserFlow, owner: &str) -> (u64, Option<(BrowserFlow, String)>) {
    let id = SIGN_IN_ATTEMPT.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let mut slot = PENDING_SIGN_IN.lock().unwrap();
    let superseded = slot.take().map(|prev| {
        if let Some(handle) = prev.handle {
            abort_pending_handle(handle);
        }
        (prev.flow, prev.owner)
    });
    *slot = Some(PendingSignIn {
        id,
        flow,
        owner: owner.to_string(),
        handle: None,
    });
    (id, superseded)
}

/// Which superseded attempt, if any, must be told it was canceled when `owner`
/// starts `flow`. Without the notice, a window whose attempt was replaced by
/// another window's stays on "Continue in your browser…" forever. Skipped when
/// the same window restarts the same flow: its new invocation already listens
/// on that event, so the cancel would resolve the new attempt's promise.
fn superseded_notice(
    prev: Option<(BrowserFlow, String)>,
    flow: BrowserFlow,
    owner: &str,
) -> Option<(BrowserFlow, String)> {
    prev.filter(|(prev_flow, prev_owner)| !(*prev_flow == flow && prev_owner == owner))
}

/// Whether `id` is still the active attempt, i.e. it hasn't been superseded
/// by a newer sign-in call or dropped by `cancel_sign_in`.
fn sign_in_attempt_active(id: u64) -> bool {
    matches!(&*PENDING_SIGN_IN.lock().unwrap(), Some(p) if p.id == id)
}

/// Attach the loopback listener task to attempt `id` now that it exists. If
/// the attempt was superseded or canceled while spawning, the slot no longer
/// matches — abort the just-spawned task immediately rather than leaking it.
fn attach_sign_in_handle(id: u64, handle: tauri::async_runtime::JoinHandle<()>) {
    let mut slot = PENDING_SIGN_IN.lock().unwrap();
    match slot.as_mut() {
        Some(p) if p.id == id => p.handle = Some(handle),
        _ => abort_pending_handle(handle),
    }
}

/// Cancel the pending browser attempt if the webview labeled `owner` started
/// it. Another window's attempt is left alone: a stale Cancel click, or a
/// window cleaning up after itself, must not abort a flow someone else is
/// waiting on. Returns the flow that was cancelled so the caller emits on the
/// event its waiter is listening to — cancelling a calendar connect with an
/// `oauth-result` would leave the frontend promise hanging until the timeout.
fn abort_pending_sign_in(owner: &str) -> Option<BrowserFlow> {
    let mut slot = PENDING_SIGN_IN.lock().unwrap();
    if !matches!(slot.as_ref(), Some(p) if p.owner == owner) {
        return None;
    }
    let p = slot.take()?;
    if let Some(handle) = p.handle {
        abort_pending_handle(handle);
    }
    Some(p.flow)
}

/// Atomically retire attempt `id` — clear the slot only if it still holds
/// `id` — and report whether it did. Used right before a result is emitted so
/// a cancel that arrives after the listener task's final await (too late for
/// `JoinHandle::abort` to stop, since abort only takes effect at an await
/// point) still prevents the stale result from being published, and so a
/// naturally completed attempt doesn't linger in the slot for a later
/// `cancel_sign_in` to emit a bogus cancellation over.
fn retire_sign_in_attempt(id: u64) -> bool {
    let mut slot = PENDING_SIGN_IN.lock().unwrap();
    match slot.as_ref() {
        Some(p) if p.id == id => {
            *slot = None;
            true
        }
        _ => false,
    }
}

/// Owns the slot for the stretch between `begin_sign_in_attempt` and the
/// moment the loopback listener task takes over. Every fallible step in that
/// prologue — bind, prepare-state, URL validation, opening the browser — would
/// otherwise leave the attempt parked in the slot on the way out, and a later
/// `cancel_sign_in` would emit a result for a flow that already died.
/// Call `release` once the listener task exists; until then, any early return
/// retires the attempt on drop.
struct SignInAttemptGuard(Option<u64>);

impl SignInAttemptGuard {
    /// See `begin_sign_in_attempt`; also returns the attempt it superseded.
    fn begin(flow: BrowserFlow, owner: &str) -> (Self, Option<(BrowserFlow, String)>) {
        let (id, superseded) = begin_sign_in_attempt(flow, owner);
        (Self(Some(id)), superseded)
    }

    fn id(&self) -> u64 {
        self.0.expect("attempt id read after release")
    }

    /// Hand the attempt to the listener task: it now owns retiring the slot,
    /// so dropping this guard must no longer do it.
    fn release(mut self) -> u64 {
        self.0.take().expect("attempt released twice")
    }
}

impl Drop for SignInAttemptGuard {
    fn drop(&mut self) {
        if let Some(id) = self.0 {
            retire_sign_in_attempt(id);
        }
    }
}

/// Deliver a browser-flow result to the webview labeled `owner`, and only to
/// it. `Emitter::emit` on a window broadcasts to every webview, so every
/// window waiting on the same event would resolve with this result — and a
/// sign-in result carries the session token.
fn emit_flow_result<S: Serialize + Clone>(
    window: &tauri::WebviewWindow,
    owner: &str,
    flow: BrowserFlow,
    payload: S,
) {
    let _ = window.emit_to(
        tauri::EventTarget::webview_window(owner),
        flow.result_event(),
        payload,
    );
}

/// Resolve `owner`'s pending wait for `flow` with the silent-cancel result.
fn emit_flow_canceled(window: &tauri::WebviewWindow, owner: &str, flow: BrowserFlow) {
    match flow {
        BrowserFlow::SignIn => emit_flow_result(
            window,
            owner,
            flow,
            SignInResult {
                success: None,
                session_token: None,
                error: Some(SIGN_IN_CANCELED.into()),
            },
        ),
        BrowserFlow::CalendarConnect => emit_flow_result(
            window,
            owner,
            flow,
            calendar_connect_error(SIGN_IN_CANCELED),
        ),
    }
}

/// Take the slot for a new attempt by `window` and tell the attempt it
/// superseded, if another window (or another flow) owned it, that it was
/// canceled. Runs before the command's first await, so the notice always
/// follows the slot swap.
fn begin_owned_attempt(window: &tauri::WebviewWindow, flow: BrowserFlow) -> SignInAttemptGuard {
    let owner = window.label();
    let (attempt, superseded) = SignInAttemptGuard::begin(flow, owner);
    if let Some((prev_flow, prev_owner)) = superseded_notice(superseded, flow, owner) {
        emit_flow_canceled(window, &prev_owner, prev_flow);
    }
    attempt
}

/// Constant-time-ish nonce check: comparing SHA-256 digests instead of the
/// raw strings keeps a local process from recovering the nonce byte-by-byte
/// through comparison timing.
fn nonce_matches(candidate: &str, expected: &str) -> bool {
    use sha2::{Digest, Sha256};
    Sha256::digest(candidate.as_bytes()) == Sha256::digest(expected.as_bytes())
}

/// 32 hex chars from the OS RNG. Binds the loopback callback to this sign-in
/// attempt so nothing else on the machine can forge a token delivery.
fn random_nonce() -> Result<String, String> {
    let mut buf = [0u8; 16];
    getrandom::fill(&mut buf).map_err(|e| format!("RNG unavailable: {e}"))?;
    Ok(hex::encode(buf))
}

/// The web-app path passed to `/oauth2/prepare-state` as `redirect`. The API's
/// sign-in callback recognizes this shape and redirects the magic-link token
/// to `http://127.0.0.1:<port>/callback` instead of the web magic-link page.
fn desktop_auth_redirect(port: u16, nonce: &str) -> String {
    format!("/desktop-auth?callback_port={port}&nonce={nonce}")
}

/// The auth URL handed to the default browser comes from server data (the
/// identity provider's own consent URL, e.g. accounts.google.com or
/// login.microsoftonline.com — its host isn't known ahead of time, so https is
/// allowed generally). The plain-http loopback exception is for local dev API
/// builds only; production must never open a local HTTP auth URL.
fn validate_browser_auth_url(url: &Url) -> Result<(), String> {
    match url.scheme() {
        "https" => Ok(()),
        #[cfg(not(feature = "prod-api"))]
        "http" if matches!(url.host_str(), Some("localhost") | Some("127.0.0.1")) => Ok(()),
        other => Err(format!("refusing to open auth URL with scheme {other}")),
    }
}

/// What a loopback callback delivered. Sign-in returns a magic-link token;
/// the Workspace connect hop returns only a status marker and no secret.
#[derive(Debug, PartialEq)]
pub(crate) enum LoopbackDelivery {
    Token(String),
    Status(String),
}

/// Parse an HTTP request line (`GET /callback?token=…&nonce=… HTTP/1.1`, or
/// `?status=…&nonce=…` for the connect hop) from the loopback listener.
/// Returns `(delivery, nonce)` for well-formed callbacks.
fn parse_loopback_callback(request_line: &str) -> Option<(LoopbackDelivery, String)> {
    let mut parts = request_line.split_whitespace();
    if parts.next() != Some("GET") {
        return None;
    }
    let target = parts.next()?;
    let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if url.path() != "/callback" {
        return None;
    }
    let mut token = None;
    let mut status = None;
    let mut nonce = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "token" if !value.is_empty() => token = Some(value.into_owned()),
            "status" if !value.is_empty() => status = Some(value.into_owned()),
            "nonce" if !value.is_empty() => nonce = Some(value.into_owned()),
            _ => {}
        }
    }
    // A token always wins: a callback carrying one is a sign-in delivery even
    // if it also carries a status, so a status parameter can never downgrade
    // sign-in into the token-less path.
    let delivery = match (token, status) {
        (Some(token), _) => LoopbackDelivery::Token(token),
        (None, Some(status)) => LoopbackDelivery::Status(status),
        (None, None) => return None,
    };
    Some((delivery, nonce?))
}

// On macOS the success page also hands the user back to the app: it redirects
// to the `oats://` scheme (see `deep_link`), so the browser offers to open oats,
// and keeps a link for a browser that blocks the automatic redirect. Nothing
// about the flow rides in that URL. Other platforms register no scheme, so the
// page there only says to close the tab.
#[cfg(target_os = "macos")]
macro_rules! callback_return_to_app {
    () => {
        concat!(
            "<p><a href=\"oats://return\" style=\"display:inline-block;margin-top:8px;",
            "padding:8px 16px;border-radius:10px;background:#1c1c1c;color:#fff;",
            "text-decoration:none;font-weight:600\">Open oats</a></p>",
            "<script>location.href=\"oats://return\";</script>"
        )
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! callback_return_to_app {
    () => {
        ""
    };
}

// Loopback responses. The success page must never echo the token, and its
// wording must match the flow that opened the browser — see
// `BrowserFlow::callback_ok_response`.
macro_rules! callback_ok_response {
    ($heading:literal, $body:literal) => {
        concat!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n",
            "<!doctype html><html><head><title>oats</title></head>",
            "<body style=\"font-family:-apple-system,system-ui,sans-serif;background:#f5f5f7;",
            "display:flex;align-items:center;justify-content:center;height:100vh;margin:0\">",
            "<div style=\"text-align:center\"><h2>",
            $heading,
            "</h2><p>",
            $body,
            "</p>",
            callback_return_to_app!(),
            "</div></body></html>"
        )
    };
}

const CALLBACK_SIGNED_IN_RESPONSE: &str = callback_ok_response!(
    "You&rsquo;re signed in",
    "You can close this tab and return to oats."
);

const CALLBACK_DONE_RESPONSE: &str = callback_ok_response!(
    "You can close this tab",
    "oats has the result. Return to the app to continue."
);

const CALLBACK_NOT_FOUND_RESPONSE: &str =
    "HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";

/// Accept loopback connections until one delivers `/callback` with a token and
/// the expected nonce. Requests that don't match get a 404 and don't consume
/// the listener, so stray or forged hits can't terminate a pending sign-in.
async fn accept_loopback_callback(
    listener: &tokio::net::TcpListener,
    expected_nonce: &str,
    flow: BrowserFlow,
    owner_label: &str,
) -> Result<LoopbackDelivery, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    loop {
        let (mut conn, _) = listener.accept().await.map_err(|e| e.to_string())?;

        // Bound per-connection work so a stalled client can't hold the loop
        // (connections are handled serially; a real browser delivers the
        // request line in milliseconds).
        let handled = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            let mut buf = vec![0u8; 8192];
            let mut len = 0;
            while len < buf.len() {
                let n = match conn.read(&mut buf[len..]).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                len += n;
                if buf[..len].windows(2).any(|w| w == b"\r\n") {
                    break;
                }
            }
            let request_line = String::from_utf8_lossy(&buf[..len])
                .lines()
                .next()
                .unwrap_or_default()
                .to_string();

            let matched = parse_loopback_callback(&request_line)
                .filter(|(_, nonce)| nonce_matches(nonce, expected_nonce))
                .map(|(delivery, _)| delivery);

            // Remember the owning window before the browser can act on the
            // success page's automatic `oats://return` navigation, so the
            // deep-link handler always finds it.
            if matched.is_some() {
                crate::deep_link::remember_return_window(owner_label);
            }

            let response = if matched.is_some() {
                flow.callback_ok_response()
            } else {
                CALLBACK_NOT_FOUND_RESPONSE
            };
            let _ = conn.write_all(response.as_bytes()).await;
            let _ = conn.shutdown().await;
            matched
        })
        .await;

        if let Ok(Some(delivery)) = handled {
            return Ok(delivery);
        }
    }
}

/// Which identity provider a browser sign-in goes through. The frontend picks
/// a command, not a provider string, so it can never send an arbitrary
/// `integration` to prepare-state.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SignInProvider {
    Google,
    Microsoft,
}

impl SignInProvider {
    /// The `/oauth2/prepare-state` body for this provider. `redirect` tells
    /// the API's sign-in callback to deliver the magic-link token to our
    /// loopback listener instead of the web app.
    fn prepare_state_body(self, redirect: &str) -> serde_json::Value {
        match self {
            // The backend expands these service names into Google scopes and
            // owns credential persistence.
            SignInProvider::Google => serde_json::json!({
                "integration": "google-signin",
                "scopes": ["calendar-readonly"],
                "newUserSignupIntent": "personal_unless_domain_autojoin",
                "redirect": redirect,
            }),
            // Identity-only: the server ignores `scopes` here, and Microsoft
            // 365 data access is a separate connect flow.
            SignInProvider::Microsoft => serde_json::json!({
                "integration": "microsoft-signin",
                "newUserSignupIntent": "personal_unless_domain_autojoin",
                "redirect": redirect,
            }),
        }
    }
}

/// Drive the post-browser half of sign-in: wait for the loopback callback,
/// exchange the magic-link token for a session, and report via `oauth-result`.
/// Delivers the result only to `window` (the webview that started this
/// attempt), never to other windows: it carries the session token. Retires
/// `attempt_id` immediately before emitting so a cancel that arrives too late
/// to abort this task (abort only takes effect at an await point, and there
/// are none left after the callback resolves) still suppresses the stale
/// result.
async fn run_browser_sign_in(
    attempt_id: u64,
    window: tauri::WebviewWindow,
    listener: tokio::net::TcpListener,
    nonce: String,
) {
    let delivery = tokio::time::timeout(
        SIGN_IN_TIMEOUT,
        accept_loopback_callback(&listener, &nonce, BrowserFlow::SignIn, window.label()),
    )
    .await;
    let result = match delivery {
        Ok(Ok(LoopbackDelivery::Token(token))) => {
            exchange_token_for_session(window.app_handle(), &token).await
        }
        // Sign-in requires a magic-link token; a status-only callback on
        // this attempt's nonce is not one.
        Ok(Ok(LoopbackDelivery::Status(_))) => SignInResult {
            success: None,
            session_token: None,
            error: Some("Sign-in callback carried no token".into()),
        },
        Ok(Err(err)) => SignInResult {
            success: None,
            session_token: None,
            error: Some(err),
        },
        Err(_) => SignInResult {
            success: None,
            session_token: None,
            error: Some("Sign-in timed out — please try again".into()),
        },
    };
    if retire_sign_in_attempt(attempt_id) {
        emit_flow_result(&window, window.label(), BrowserFlow::SignIn, result);
    }
}

/// Browser OAuth sign-in through `provider`, in the user's default browser
/// (native webviews break passkeys and are blocked by identity providers). A
/// loopback listener bound before the flow starts receives the magic-link
/// token from the API's desktop redirect, and the token is exchanged for a
/// session. Only the prepare-state body depends on the provider.
async fn browser_oauth_sign_in(
    window: tauri::WebviewWindow,
    provider: SignInProvider,
) -> Result<SignInResult, String> {
    use tauri_plugin_opener::OpenerExt;

    // Register this attempt before any await — a cancel that arrives while
    // prepare-state is in flight still has something in the slot to cancel,
    // instead of being silently dropped because no listener task exists yet.
    // This also supersedes any still-pending attempt (e.g. the user closed
    // the browser tab and clicked Sign in again). The guard retires it again
    // if any step below fails before the listener task takes ownership. The
    // superseded attempt's window is told it was canceled (see
    // `superseded_notice`).
    let attempt = begin_owned_attempt(&window, BrowserFlow::SignIn);
    let attempt_id = attempt.id();

    // Bind before prepare-state so the advertised port is already ours.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| format!("bind loopback listener: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let nonce = random_nonce()?;

    // Step 1: Get the OAuth redirect URL from the API.
    let client = http_client();
    let response = client
        .post(format!("{}/oauth2/prepare-state", api_base_url()))
        .header(CONTENT_TYPE, "application/json")
        .json(&provider.prepare_state_body(&desktop_auth_redirect(port, &nonce)))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !sign_in_attempt_active(attempt_id) {
        return Ok(SignInResult {
            success: None,
            session_token: None,
            error: Some(SIGN_IN_CANCELED.into()),
        });
    }

    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Ok(SignInResult {
            success: None,
            session_token: None,
            error: Some(format!("API returned {status}")),
        });
    }

    let body: PrepareStateResponse = response.json().await.map_err(|e| e.to_string())?;

    if !sign_in_attempt_active(attempt_id) {
        return Ok(SignInResult {
            success: None,
            session_token: None,
            error: Some(SIGN_IN_CANCELED.into()),
        });
    }

    // Step 2: Hand the auth URL to the default browser.
    let auth_url = Url::parse(&body.redirect_url).map_err(|e| e.to_string())?;
    validate_browser_auth_url(&auth_url)?;

    if !sign_in_attempt_active(attempt_id) {
        return Ok(SignInResult {
            success: None,
            session_token: None,
            error: Some(SIGN_IN_CANCELED.into()),
        });
    }

    window
        .opener()
        .open_url(body.redirect_url, None::<&str>)
        .map_err(|e| e.to_string())?;

    // Step 3: Wait for the browser to hit the loopback callback. If this
    // attempt was superseded or canceled while the browser was opening,
    // `attach_sign_in_handle` aborts the task instead of letting it run.
    let attempt_id = attempt.release();
    let handle =
        tauri::async_runtime::spawn(run_browser_sign_in(attempt_id, window, listener, nonce));
    attach_sign_in_handle(attempt_id, handle);

    // Return immediately — the frontend listens for the "oauth-result" event
    Ok(SignInResult {
        success: None,
        session_token: None,
        error: None,
    })
}

/// Sign in with Google. See `browser_oauth_sign_in`.
#[tauri::command]
pub async fn google_sign_in(window: tauri::WebviewWindow) -> Result<SignInResult, String> {
    browser_oauth_sign_in(window, SignInProvider::Google).await
}

/// Sign in with Microsoft (Entra ID). Identity only: it grants no Calendar
/// access. See `browser_oauth_sign_in`.
#[tauri::command]
pub async fn microsoft_sign_in(window: tauri::WebviewWindow) -> Result<SignInResult, String> {
    browser_oauth_sign_in(window, SignInProvider::Microsoft).await
}

/// Abort the calling window's pending browser flow (the user gave up
/// waiting): a sign-in with either provider, or the Calendar connect hop.
/// Resolves that window's pending wait with the silent-cancel error. A flow
/// another window started is not this window's to cancel, so it keeps running.
#[tauri::command]
pub async fn cancel_sign_in(window: tauri::WebviewWindow) -> Result<(), String> {
    let owner = window.label();
    if let Some(flow) = abort_pending_sign_in(owner) {
        emit_flow_canceled(&window, owner, flow);
    }
    Ok(())
}

/// Outcome of the Workspace connect hop. `status` mirrors the marker the API's
/// callback put on the loopback URL: "connected", or "no_calendar_scope" when
/// the user unticked Calendar on the granular-consent screen.
#[derive(Clone, Serialize)]
pub struct CalendarConnectResult {
    pub status: Option<String>,
    pub error: Option<String>,
}

fn calendar_connect_error(message: impl Into<String>) -> CalendarConnectResult {
    CalendarConnectResult {
        status: None,
        error: Some(message.into()),
    }
}

/// Wait for the connect callback and report via `calendar-connect-result`.
/// Mirrors `run_browser_sign_in`, but nothing secret crosses the loopback —
/// only the status marker — so there is no token to exchange.
async fn run_calendar_connect(
    attempt_id: u64,
    window: tauri::WebviewWindow,
    listener: tokio::net::TcpListener,
    nonce: String,
) {
    let delivery = tokio::time::timeout(
        SIGN_IN_TIMEOUT,
        accept_loopback_callback(
            &listener,
            &nonce,
            BrowserFlow::CalendarConnect,
            window.label(),
        ),
    )
    .await;
    let result = match delivery {
        Ok(Ok(LoopbackDelivery::Status(status))) => CalendarConnectResult {
            status: Some(status),
            error: None,
        },
        // A token on this attempt's nonce means the sign-in callback landed
        // here. Never exchange it — this flow already holds a session, and
        // the token belongs to the sign-in attempt that minted the nonce.
        Ok(Ok(LoopbackDelivery::Token(_))) => {
            calendar_connect_error("Unexpected sign-in callback during calendar connect")
        }
        Ok(Err(err)) => calendar_connect_error(err),
        Err(_) => calendar_connect_error("Connecting Calendar timed out — please try again"),
    };
    if retire_sign_in_attempt(attempt_id) {
        emit_flow_result(
            &window,
            window.label(),
            BrowserFlow::CalendarConnect,
            result,
        );
    }
}

/// Second hop of desktop Google auth: acquire Calendar read access through the
/// authenticated Workspace connect flow, which sets `include_granted_scopes`
/// and is therefore additive — it can never narrow an existing grant the way
/// sign-in would. Only run when `/desktop/google-calendar-status` reports
/// Calendar missing.
#[tauri::command]
pub async fn connect_google_calendar(
    window: tauri::WebviewWindow,
) -> Result<CalendarConnectResult, String> {
    use tauri_plugin_opener::OpenerExt;

    let app = window.app_handle().clone();

    // Offline mode must make no network calls at all. Calendar sync is an
    // Ariso-cloud feature, so this is unreachable in Local by design.
    if active_backend(&app) == "local" {
        return Err("Calendar connect is unavailable on the Local backend".into());
    }

    let Some(session_token) = get_session_token(&app) else {
        return Err("Not signed in".into());
    };

    // As in `browser_oauth_sign_in`: the guard hands the slot back if any step below
    // fails before the listener task takes ownership of the attempt, and the
    // superseded attempt's window is told it was canceled.
    let attempt = begin_owned_attempt(&window, BrowserFlow::CalendarConnect);
    let attempt_id = attempt.id();

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| format!("bind loopback listener: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let nonce = random_nonce()?;

    // Authenticated, unlike sign-in's prepare-state: the API resolves the
    // caller's Google Workspace MCP server row from the session.
    let client = http_client();
    let response = client
        .post(format!("{}/oauth2/prepare-state", api_base_url()))
        .header(CONTENT_TYPE, "application/json")
        .header(AUTHORIZATION, format!("Bearer {session_token}"))
        .json(&serde_json::json!({
            "integration": "googleWorkspace",
            "scopes": ["calendar-readonly"],
            "redirect": desktop_auth_redirect(port, &nonce),
        }))
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !sign_in_attempt_active(attempt_id) {
        return Ok(calendar_connect_error(SIGN_IN_CANCELED));
    }

    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Ok(calendar_connect_error(format!("API returned {status}")));
    }

    let body: PrepareStateResponse = response.json().await.map_err(|e| e.to_string())?;

    if !sign_in_attempt_active(attempt_id) {
        return Ok(calendar_connect_error(SIGN_IN_CANCELED));
    }

    let auth_url = Url::parse(&body.redirect_url).map_err(|e| e.to_string())?;
    validate_browser_auth_url(&auth_url)?;

    if !sign_in_attempt_active(attempt_id) {
        return Ok(calendar_connect_error(SIGN_IN_CANCELED));
    }

    window
        .opener()
        .open_url(body.redirect_url, None::<&str>)
        .map_err(|e| e.to_string())?;

    let attempt_id = attempt.release();
    let handle =
        tauri::async_runtime::spawn(run_calendar_connect(attempt_id, window, listener, nonce));
    attach_sign_in_handle(attempt_id, handle);

    // The frontend listens for "calendar-connect-result".
    Ok(CalendarConnectResult {
        status: None,
        error: None,
    })
}

async fn exchange_token_for_session(
    app: &tauri::AppHandle,
    token: &str,
) -> SignInResult {
    let client = http_client();

    let response = match client
        .get(format!("{}/auth/check", api_base_url()))
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(CONTENT_TYPE, "application/json")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return SignInResult {
                success: None,
                session_token: None,
                error: Some(e.to_string()),
            };
        }
    };

    if !response.status().is_success() {
        let status = response.status().as_u16();
        return SignInResult {
            success: None,
            session_token: None,
            error: Some(format!("Auth check failed: {status}")),
        };
    }

    let session_token = session_token_from_cookies(response.headers()).unwrap_or_default();

    if !session_token.is_empty() {
        if let Err(e) = set_session_token(app, &session_token) {
            return SignInResult {
                success: None,
                session_token: None,
                error: Some(e),
            };
        }
    }

    SignInResult {
        success: Some(true),
        session_token: Some(session_token),
        error: None,
    }
}

/// Check if there is a valid existing session
#[tauri::command]
pub async fn check_session(app: tauri::AppHandle) -> Result<Option<SessionResult>, String> {
    let token = match get_session_token(&app) {
        Some(t) => t,
        None => return Ok(None),
    };

    let client = http_client();
    let response = client
        .get(format!("{}/auth/session", api_base_url()))
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(CONTENT_TYPE, "application/json")
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !response.status().is_success() {
        return Ok(None);
    }

    Ok(Some(SessionResult {
        session_token: token,
    }))
}

/// Clear the stored session
#[tauri::command]
pub async fn sign_out(app: tauri::AppHandle) -> Result<(), String> {
    clear_session_token(&app)
}

/// Proxy API requests with authentication
#[tauri::command]
pub async fn api_request(
    app: tauri::AppHandle,
    method: String,
    path: String,
    body: Option<serde_json::Value>,
) -> Result<ApiResponse, String> {
    let token = get_session_token(&app).unwrap_or_default();
    let client = http_client();
    let url = format!("{}{}", api_base_url(), path);

    let mut request = match method.to_uppercase().as_str() {
        "GET" => client.get(&url),
        "POST" => client.post(&url),
        "PUT" => client.put(&url),
        "PATCH" => client.patch(&url),
        "DELETE" => client.delete(&url),
        _ => return Err(format!("Unsupported HTTP method: {method}")),
    };

    request = request
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(CONTENT_TYPE, "application/json");

    if let Some(body) = body {
        if method.to_uppercase() != "GET" {
            request = request.json(&body);
        }
    }

    let response = request.send().await.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let data: serde_json::Value = response
        .json()
        .await
        .unwrap_or(serde_json::Value::Null);

    // Both windows that show the account ask this, so it keeps the stored
    // organization current without another request.
    if status == 200 && path == "/auth/me" {
        remember_session_org(&app, &token, &data);
    }

    Ok(ApiResponse { status, data })
}

/// Upload a file via multipart/form-data with authentication
#[tauri::command]
pub async fn upload_file(
    app: tauri::AppHandle,
    path: String,
    file_data: Vec<u8>,
    file_name: String,
    fields: std::collections::HashMap<String, String>,
) -> Result<ApiResponse, String> {
    let token = get_session_token(&app).unwrap_or_default();
    let client = http_client();
    let url = format!("{}{}", api_base_url(), path);

    let file_part = reqwest::multipart::Part::bytes(file_data)
        .file_name(file_name)
        .mime_str("audio/mpeg")
        .map_err(|e| e.to_string())?;

    let mut form = reqwest::multipart::Form::new().part("file", file_part);

    for (key, value) in fields {
        form = form.text(key, value);
    }

    let response = client
        .post(&url)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .multipart(form)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let status = response.status().as_u16();
    let data: serde_json::Value = response.json().await.unwrap_or(serde_json::Value::Null);

    Ok(ApiResponse { status, data })
}

#[tauri::command]
pub async fn set_tray_recording(app: tauri::AppHandle, is_recording: bool, is_paused: bool) -> Result<(), String> {
    let state = app.state::<crate::recording_state::RecordingState>();
    if is_recording {
        // Mark capture before redrawing the tray so the title refresh sees the
        // active recording and clears the countdown text in the menu bar.
        state.mark_capture_active();
        // Cached so a later identity-only menu rebuild keeps the right
        // Pause/Resume row (see tray::refresh_recording_menu).
        state.set_paused(is_paused);
    } else {
        state.clear();
        let _ = app.emit("recording://state", false);
    }
    crate::tray::set_menu(&app, is_recording, is_paused);
    Ok(())
}

/// Tell the native side what the active recording is attached to, so the tray's
/// recording menu can name it and open it. Called by the recorder window
/// whenever a real identity becomes known: a calendar-matched Ariso meeting, an
/// ad-hoc meeting created for an unmatched auto-trigger, a picker-selected
/// meeting, or a local recording's resolved default label.
///
/// Local recordings pass `meeting_id: None` — they have no server-side meeting
/// — and the tray routes their click through the same `recording://reveal`
/// broadcast the floating pill already uses.
#[tauri::command]
pub async fn set_recording_meeting(
    app: tauri::AppHandle,
    meeting_id: Option<i64>,
    title: Option<String>,
) -> Result<(), String> {
    let state = app.state::<crate::recording_state::RecordingState>();
    // An identity push races the stop path: finalize clears the state via
    // `set_tray_recording(false)` and can then resolve a meeting id (an
    // unattached Ariso upload), which must not repopulate the state after the
    // recording ended. `set_recording_meeting` performs the active check and
    // both writes under one lock and reports whether it took — a check here
    // followed by a separate write would let `clear()` interleave between them.
    if !state.set_recording_meeting(meeting_id, title) {
        return Ok(());
    }
    crate::tray::refresh_recording_menu(&app);
    Ok(())
}

#[tauri::command]
pub async fn create_settings_window(app: tauri::AppHandle) -> Result<(), String> {
    open_settings_window(&app)
}

/// Show or create the one Settings window. The creation lock protects the
/// check/build pair so simultaneous native launchers cannot register duplicate
/// webviews under the same label.
pub(crate) fn open_settings_window(app: &tauri::AppHandle) -> Result<(), String> {
    let _creation = SETTINGS_WINDOW_CREATION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.unminimize();
        win.show().map_err(|e: tauri::Error| e.to_string())?;
        win.set_focus().map_err(|e: tauri::Error| e.to_string())?;
        return Ok(());
    }

    let win = crate::window_style::settings_window_builder(app)
        .build()
        .map_err(|e| e.to_string())?;
    if let Err(e) = crate::window_style::install_settings_window_behavior(&win) {
        let _ = win.destroy();
        return Err(e.to_string());
    }
    win.show().map_err(|e| e.to_string())?;
    win.set_focus().map_err(|e| e.to_string())?;

    Ok(())
}

/// Reject a vault path that isn't absolute. Split out so it is unit-testable
/// without an AppHandle.
pub(crate) fn validate_vault_path(path: &str) -> Result<(), String> {
    if !std::path::Path::new(path).is_absolute() {
        return Err("Vault path must be an absolute directory.".to_string());
    }
    Ok(())
}

/// The active local vault directory (resolved absolute path), for Settings.
#[tauri::command]
pub fn get_vault_dir() -> Result<String, String> {
    Ok(crate::vault::vault_root()?.to_string_lossy().into_owned())
}

/// Point the local backend at a new vault directory. Treats it as a fresh,
/// independent store: no existing data is copied. Rejected while recording.
#[tauri::command]
pub fn set_vault_dir(app: tauri::AppHandle, path: String) -> Result<(), String> {
    if app
        .state::<crate::recording_state::RecordingState>()
        .is_active()
    {
        return Err("Can't change the vault while recording.".to_string());
    }
    validate_vault_path(&path)?;
    let dir = std::path::PathBuf::from(&path);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create vault dir: {e}"))?;
    let previous = crate::vault::current_vault_override();
    crate::vault::set_vault_override(dir);
    // Run all fallible steps; on any failure, restore the previous vault state
    // so the process and the persisted setting stay in sync.
    let result = (|| -> Result<(), String> {
        crate::vault::ensure_vault()?;
        let store = app.store(SETTINGS_PATH).map_err(|e| e.to_string())?;
        store.set("vaultDir", serde_json::json!(path));
        store.save().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if result.is_err() {
        crate::vault::restore_vault_override(previous);
        return result;
    }
    let _ = app.emit("vault://changed", ());
    Ok(())
}

/// Open the dedicated first-run onboarding window. It is separate from Settings
/// so a fresh install can explain sign-in before the main preferences surface.
#[tauri::command]
pub async fn create_onboarding_window(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    // Focus if already exists
    if let Some(win) = app.get_webview_window("onboarding") {
        win.show().map_err(|e: tauri::Error| e.to_string())?;
        win.set_focus().map_err(|e: tauri::Error| e.to_string())?;
        return Ok(());
    }

    WebviewWindowBuilder::new(&app, "onboarding", WebviewUrl::App("/#/onboarding".into()))
        .title("Welcome to oats")
        .inner_size(450.0, 600.0)
        .resizable(false)
        .center()
        .build()
        .map_err(|e| e.to_string())?;

    Ok(())
}

/// Build the waveform window's route, appending the optional `localAppendId`
/// value plus the `forceNew` and `auto` query flags.
/// Kept pure so the wiring is unit-testable — `mic_monitor` composes its launch
/// parameters through it to assert what the auto path actually opens.
pub(crate) fn waveform_url(
    meeting_id: Option<i64>,
    auto: bool,
    local_append_id: Option<&str>,
    force_new: bool,
) -> String {
    let mut url = match meeting_id {
        Some(id) => format!("/#/waveform?meetingId={id}"),
        None => "/#/waveform".to_string(),
    };
    let mut push = |part: &str| {
        url.push_str(if url.contains('?') { "&" } else { "?" });
        url.push_str(part);
    };
    if let Some(id) = local_append_id {
        push(&format!("localAppendId={id}"));
    }
    if force_new {
        push("forceNew=1");
    }
    if auto {
        push("auto=1");
    }
    url
}

/// How long a queued recording waits for the incumbent pill to stand down
/// before the request is dropped. The recorder answers `recorder://yield` from
/// an idle post-upload state, so this only needs to cover event delivery plus
/// the window close; a pill that is genuinely busy never answers at all.
const YIELD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Bound on waiting for the `"waveform"` label to be free after the incumbent
/// pill's `Destroyed` event, before re-opening in its place.
const YIELD_REOPEN_POLLS: u32 = 20;
const YIELD_REOPEN_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// Payload for the `recording://start-failed` event emitted when a queued
/// recording's yield request expires (#320).
///
/// The incumbent pill refuses to stand down in two states the user must not
/// have confused: `capture_active()` is set while audio is actually being
/// recorded and cleared on stop, before the upload runs — so telling someone
/// mid-recording to "wait for the upload to finish" describes a wait that never
/// ends. The frontend turns `reason` into user-facing copy and names the meeting
/// when it can resolve `meeting_id`; only it has meeting titles.
fn yield_expired_payload(capturing: bool, meeting_id: Option<i64>) -> serde_json::Value {
    serde_json::json!({
        "reason": if capturing { "capturing" } else { "uploading" },
        "meetingId": meeting_id,
    })
}

/// Shared helper to open the waveform recording window. Used by the
/// `start_recording_window` command, the tray (Local backend path), and the
/// auto mic monitor. `auto` adds `auto=1` to the URL and tags the shared
/// `RecordingState` as an auto recording. `force_new` adds `forceNew=1`,
/// telling the recorder to skip the 5-minute auto-append window and always
/// dock to a brand-new recording id.
///
/// Only one recorder pill exists at a time. When one is already up this
/// negotiates a handoff rather than no-opping: see the `recorder://yield`
/// exchange below.
pub(crate) fn open_waveform_window(
    app: &tauri::AppHandle,
    meeting_id: Option<i64>,
    local_append_id: Option<String>,
    force_new: bool,
    auto: bool,
) -> Result<(), String> {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    if let Some(picker) = app.get_webview_window("meeting-picker") {
        let _ = picker.close();
    }
    if let Some(existing) = app.get_webview_window("waveform") {
        // Backfill the lifecycle claim for a registered window that still owns
        // capture, upload, retry, or its native close transition.
        let state = app.state::<crate::recording_state::RecordingState>();
        let _ = state.try_claim_window();
        let _ = existing.set_focus();
        // The pill outlives capture: it lingers through the upload and stays up
        // indefinitely on a failed one so the user can retry. Such a stale pill
        // must not silently swallow a new recording (#313), so ask it to stand
        // down and re-open once it's actually gone (see the Destroyed handler
        // below). It refuses while still capturing or uploading — then the
        // queued request expires and the focus above is all that happens. Tell
        // the frontend which recording is in the way, and in which state, so the
        // user gets an accurate explanation (#320) instead of a launch spinner
        // that hangs forever.
        let token = state.queue_reopen(meeting_id, local_append_id, force_new, auto);
        let _ = app.emit("recorder://yield", ());
        let app_for_expiry = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(YIELD_TIMEOUT).await;
            let state = app_for_expiry.state::<crate::recording_state::RecordingState>();
            if state.expire_reopen(token) {
                // Read the blocking state only after the request is confirmed
                // dropped, so the reason describes the pill that outlasted the
                // handshake rather than whatever it was doing 3s ago.
                let payload =
                    yield_expired_payload(state.capture_active(), state.active_meeting_id());
                let _ = app_for_expiry.emit("recording://start-failed", payload);
            }
        });
        return Ok(());
    }
    let recording_state = app.state::<crate::recording_state::RecordingState>();
    if !recording_state.try_claim_window() {
        // Another launcher is between its preflight check and native window
        // registration. Treat this request as idempotent instead of creating
        // a second recorder pill.
        if let Some(existing) = app.get_webview_window("waveform") {
            let _ = existing.set_focus();
        }
        return Ok(());
    }
    // The floating pill is drawn natively (see recorder_pill); this window only
    // hosts the recording and never paints.
    let show_pill = crate::recorder_pill::should_show_now(app);
    let url = waveform_url(meeting_id, auto, local_append_id.as_deref(), force_new);
    let win = match WebviewWindowBuilder::new(app, "waveform", WebviewUrl::App(url.into()))
        .title("")
        // The size the webview pill used to have; the window is empty and
        // click-through, so it only matters that it's a real on-screen window.
        .inner_size(92.0, 284.0)
        // Born visible: webviews don't reliably resolve getUserMedia for a
        // hidden window, so it stays on screen (painting nothing, ignoring the
        // cursor) until capture starts. The visibility watcher hides it then
        // (set_tray_recording marks capture active).
        // Throttling is disabled so the hidden webview keeps recording and
        // broadcasting recorder://state.
        .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
        .decorations(false)
        .always_on_top(true)
        .resizable(false)
        .transparent(true)
        .shadow(false)
        .skip_taskbar(true)
        .build()
    {
        Ok(win) => win,
        Err(error) => {
            recording_state.release_window_claim();
            return Err(error.to_string());
        }
    };
    // The window never paints and must not intercept clicks meant for
    // whatever is beneath its (arbitrarily placed, always-on-top) rectangle.
    if let Err(error) = win.set_ignore_cursor_events(true) {
        let _ = win.close();
        recording_state.release_window_claim();
        return Err(error.to_string());
    }

    // Capture may stop before upload/close completes. Keep the one-window
    // claim until this native window is actually destroyed.
    let app_for_event = app.clone();
    win.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            crate::recorder_pill::destroy_native(&app_for_event);
            let state = app_for_event.state::<crate::recording_state::RecordingState>();
            state.clear();
            state.release_window_claim();
            // A recorder that died without stopping must not leave the speech
            // model loaded.
            app_for_event
                .state::<crate::live_transcript::LiveTranscripts>()
                .close();
            let _ = app_for_event.emit("recording://state", false);
            // Same path also restores the idle tray menu and icon; otherwise a
            // force-closed recorder leaves the menu bar claiming we are still
            // recording. A queued re-open re-arms the recording menu itself
            // once the new pill is up.
            crate::tray::set_menu(&app_for_event, false, false);
            // A recording was requested while this pill still held the window
            // slot and it has now stood down, so honor that request.
            if let Some(next) = state.take_reopen() {
                let app_for_reopen = app_for_event.clone();
                tauri::async_runtime::spawn(async move {
                    // This event and Tauri's own deregistration of the window
                    // race. Wait for the label to actually be free before
                    // re-opening.
                    let mut freed = false;
                    for _ in 0..YIELD_REOPEN_POLLS {
                        if app_for_reopen.get_webview_window("waveform").is_none() {
                            freed = true;
                            break;
                        }
                        tokio::time::sleep(YIELD_REOPEN_POLL_INTERVAL).await;
                    }
                    // Give up rather than re-open into a still-registered
                    // label: that would rediscover the dying window, emit a
                    // second yield nothing is left to answer, and leave a
                    // queued request that only expires — or worse, gets
                    // honored later by an unrelated close.
                    if !freed {
                        eprintln!(
                            "waveform: window still registered {}ms after Destroyed; dropping the queued re-open",
                            (YIELD_REOPEN_POLLS as u128) * YIELD_REOPEN_POLL_INTERVAL.as_millis()
                        );
                        return;
                    }
                    // Window creation must happen on the main thread.
                    let app_main = app_for_reopen.clone();
                    let _ = app_for_reopen.run_on_main_thread(move || {
                        if let Err(error) = open_waveform_window(
                            &app_main,
                            next.meeting_id,
                            next.local_append_id,
                            next.force_new,
                            next.auto,
                        ) {
                            eprintln!("waveform: re-open after yield failed: {error}");
                        }
                    });
                });
            }
        }
    });

    // The application menu is useful on normal Windows windows, but inheriting
    // it here adds a File/Edit/View/Window strip to an otherwise frameless
    // recorder pill. Remove it on this window only.
    #[cfg(target_os = "windows")]
    if let Err(error) = win.remove_menu() {
        let _ = win.close();
        return Err(format!("failed to remove waveform window menu: {error}"));
    }

    let source = if auto {
        crate::recording_state::RecordingSource::Auto
    } else {
        crate::recording_state::RecordingSource::Manual
    };
    app.state::<crate::recording_state::RecordingState>()
        .set(source, meeting_id);
    let _ = app.emit("recording://state", true);

    crate::tray::set_menu(app, true, false);

    // Show the pill only while the library window (with its embedded
    // recorder strip) can't be seen — minimized or closed.
    crate::recorder_pill::create_native(app, show_pill);
    crate::recorder_pill::spawn_watcher(app, show_pill);

    // Tell every window (the library in particular) which meeting the new
    // recording is attached to, so it can surface that meeting immediately.
    let _ = app.emit(
        "recording://started",
        serde_json::json!({ "meetingId": meeting_id }),
    );
    Ok(())
}

/// Gate recording on a valid session for the Ariso backend. The Local backend
/// needs no auth and is never gated on model state: recording starts
/// immediately and any missing on-device model download is nudged in the
/// background. When the Ariso user is signed out, surface the (pre-created)
/// Settings window and emit `tray://show-sign-in-prompt` so its sign-in banner
/// appears, then report `false` so the caller aborts. Mirrors the tray's
/// session gate so every recording entry point behaves identically.
async fn ensure_recording_allowed(app: &tauri::AppHandle) -> bool {
    if active_backend(app) == "local" {
        // Local recording is never blocked on model state — start it
        // immediately, nudging any missing download in the background.
        if !local_models_ready() {
            request_local_model_downloads(app);
        }
        return true;
    }
    if is_session_valid(app).await {
        return true;
    }
    let _ = open_settings_window(app);
    let _ = app.emit("tray://show-sign-in-prompt", ());
    false
}

/// Open the waveform recording window, optionally attaching to an existing
/// meeting id. Closes the meeting-picker window if present and flips the
/// tray menu to the recording state. `force_new` (default `false` when
/// omitted) requests a brand-new local recording that skips the 5-minute
/// auto-append window.
#[tauri::command]
pub async fn start_recording_window(
    app: tauri::AppHandle,
    meeting_id: Option<i64>,
    local_append_id: Option<String>,
    force_new: Option<bool>,
) -> Result<(), String> {
    if !ensure_recording_allowed(&app).await {
        return Err("sign-in required".to_string());
    }
    open_waveform_window(&app, meeting_id, local_append_id, force_new.unwrap_or(false), false)
}

/// Show/focus the meeting-picker window, building it if absent. Shared by the
/// tray (Ariso path) and the `open_meeting_picker` command so both open the
/// picker identically.
pub(crate) fn open_meeting_picker_window(
    app: &tauri::AppHandle,
    default_meeting_id: Option<i64>,
) -> Result<(), String> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    if let Some(picker) = app.get_webview_window("meeting-picker") {
        let _ = picker.show();
        let _ = picker.set_focus();
        return Ok(());
    }
    let route = match default_meeting_id {
        Some(id) => format!("/#/meeting-picker?defaultMeetingId={id}"),
        None => "/#/meeting-picker".to_string(),
    };
    WebviewWindowBuilder::new(app, "meeting-picker", WebviewUrl::App(route.into()))
        .title("Select a meeting")
        .inner_size(400.0, 500.0)
        .resizable(false)
        .center()
        .skip_taskbar(true)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Open (or focus) the meeting-picker window. Invoked by the library's
/// start-recording button for picker-using backends.
#[tauri::command]
pub async fn open_meeting_picker(
    app: tauri::AppHandle,
    default_meeting_id: Option<i64>,
) -> Result<(), String> {
    if !ensure_recording_allowed(&app).await {
        return Err("sign-in required".to_string());
    }
    open_meeting_picker_window(&app, default_meeting_id)
}

/// PUT binary data to a presigned URL (bypasses CORS via native HTTP client)
#[tauri::command]
pub async fn put_presigned(
    url: String,
    data: Vec<u8>,
    content_type: String,
) -> Result<u16, String> {
    let client = http_client();
    let response = client
        .put(&url)
        .header(CONTENT_TYPE, content_type.as_str())
        .body(data)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    Ok(response.status().as_u16())
}

#[derive(Serialize)]
pub struct DesktopConfig {
    #[serde(rename = "pusherKey")]
    pub pusher_key: String,
    #[serde(rename = "pusherCluster")]
    pub pusher_cluster: String,
    #[serde(rename = "webAppBaseUrl")]
    pub web_app_base_url: String,
    /// Empty when this build has no diagnostics endpoint; the frontend treats
    /// that as "diagnostics unavailable" and never initializes Sentry.
    #[serde(rename = "sentryDsn")]
    pub sentry_dsn: String,
}

/// Returns build-baked client config (Pusher key/cluster, web app base URL,
/// Sentry DSN).
#[tauri::command]
pub fn get_desktop_config() -> DesktopConfig {
    DesktopConfig {
        pusher_key: PUSHER_KEY.to_string(),
        pusher_cluster: PUSHER_CLUSTER.to_string(),
        web_app_base_url: web_app_base_url(),
        sentry_dsn: sentry_dsn(),
    }
}

#[tauri::command]
pub fn list_local_recordings() -> Result<Vec<crate::storage::RecordingSummary>, String> {
    let root = crate::vault::meta_root()?;
    let mut summaries = crate::storage::list_recordings(&root)?;
    // Overlay vault note presence (a user may have deleted a vault note; a new
    // recording's note lives only in the vault, not as ari-note.md).
    let vault_notes = crate::vault::scan_vault()?;
    let vault_root = crate::vault::vault_root()?;
    for s in &mut summaries {
        if vault_notes.contains_key(&s.id) {
            s.has_note = true;
            // A present note wins over a stale `notes_error` — but not over a
            // notes run that is still in flight (the note is a preview).
            if !s.notes_in_progress {
                s.notes_status = crate::storage::NotesStatus::Ready;
            }
        }
        if let Some(af) = &s.audio_file {
            // New recording: audio lives in the vault; reflect real existence
            // (a user may have deleted the attachment in Obsidian).
            s.has_audio = crate::vault::audio_path(&vault_root, af).is_file();
        }
        // Legacy (audio_file None): has_audio already reflects recording.mp3.
    }
    Ok(summaries)
}

/// One vault note's tasks, keyed by the recording that produced the note.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultTaskGroup {
    pub oats_id: String,
    pub tasks: Vec<crate::vault::NoteTask>,
}

/// Every Obsidian task — open and done — in the vault's oats-generated notes,
/// grouped by recording. Done tasks come back so the Todos view can show its
/// Completed section; each task carries the body line and raw text that
/// `set_vault_task_done` guards on. Notes with no tasks are omitted;
/// unreadable notes are skipped with the same "skip junk" tolerance as
/// `list_local_recordings`. Sorted by id so the result is stable (`scan_vault`
/// returns a HashMap).
#[tauri::command]
pub fn list_vault_tasks() -> Result<Vec<VaultTaskGroup>, String> {
    let mut groups = Vec::new();
    for (oats_id, path) in crate::vault::scan_vault()? {
        let Ok(contents) = std::fs::read_to_string(&path) else { continue };
        let tasks = crate::vault::note_tasks(&contents);
        if !tasks.is_empty() {
            groups.push(VaultTaskGroup { oats_id, tasks });
        }
    }
    groups.sort_by(|a, b| a.oats_id.cmp(&b.oats_id));
    Ok(groups)
}

/// Tick (or untick) one task in a recording's vault note from the AI Notes
/// pane, closing (or reopening) its todo. `line` indexes the notes body the
/// pane rendered and `expected` is that line's text as rendered; a note edited
/// in Obsidian since then is rejected rather than ticking the wrong task.
/// Returns the updated notes body.
#[tauri::command]
pub fn set_vault_task_done(
    id: String,
    line: usize,
    expected: String,
    done: bool,
) -> Result<String, String> {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    crate::vault::update_note_task(&id, line, &expected, done, &today)
}

/// Lightweight status for a single local recording, used by the detail panel's
/// generation poller. Reads only that recording's `meta.json` and probes its
/// two artifact files, deriving the AI-notes state the list summary omits.
#[tauri::command]
pub fn local_recording_status(
    id: String,
) -> Result<crate::storage::RecordingStatusView, String> {
    crate::storage::validate_recording_id(&id)?;
    let dir = recording_dir(&id)?;
    let meta = crate::storage::read_meta(&dir)?;
    let has_note =
        dir.join("ari-note.md").is_file() || crate::vault::find_note(&id)?.is_some();
    let has_transcript = dir.join("transcript.md").is_file();
    let notes_status = crate::storage::derive_notes_status(
        has_note,
        meta.notes_error.as_deref(),
        meta.notes_in_progress,
    );
    let preview_checkpoints = meta.preview.as_ref().map(|p| p.checkpoints).unwrap_or(0);
    Ok(crate::storage::RecordingStatusView {
        status: meta.status,
        has_transcript,
        has_note,
        notes_status,
        preview_checkpoints,
        notes_written: meta.notes_written,
        error: meta.error,
    })
}

/// Non-binary arguments of [`buffer_pending_audio`], carried in the
/// `x-oats-meta` header because the audio itself occupies the request body.
#[derive(serde::Deserialize)]
pub struct BufferPendingAudioArgs {
    pub meta: crate::storage::PendingUploadMeta,
}

/// Buffer a stopped Ariso recording's mp3 + metadata on disk before the upload
/// attempt, keyed by its ISO `created_at`. Returns the sanitized id.
///
/// Takes the mp3 as a raw IPC body for the same reason as
/// `local_finalize_recording` — see `raw_ipc` for the measurements.
#[tauri::command]
pub async fn buffer_pending_audio(
    app: tauri::AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<String, String> {
    let audio = crate::raw_ipc::body_bytes(&request)?;
    let BufferPendingAudioArgs { mut meta } = crate::raw_ipc::meta(&request)?;
    // So a retry after a workspace switch can't upload it to the wrong one.
    // Just after a sign-in the organization isn't stored yet: learn it now
    // rather than leave the buffer untagged. Only if that fails (e.g. offline)
    // is it written untagged, since keeping the audio comes first.
    meta.organization_id = match get_session_org(&app) {
        Some(org) => Some(org),
        None if active_backend(&app) != "local" => {
            crate::workspace::fetch_session_org(&app).await.ok()
        }
        None => None,
    };
    let root = crate::storage::ariso_root()?;
    // Borrowed straight through to the write — no copy of the mp3.
    crate::storage::write_pending_audio(&root, &meta, audio)
}

/// Remove the buffered mp3 for `created_at` (idempotent). Called after a
/// confirmed upload and on explicit dismiss of a failed one.
#[tauri::command]
pub fn discard_pending_audio(created_at: String) -> Result<(), String> {
    let root = crate::storage::ariso_root()?;
    crate::storage::discard_pending_audio(&root, &created_at)
}

/// List buffered pending uploads (oldest-first) for the Library's resume UI.
#[tauri::command]
pub fn list_pending_uploads() -> Result<Vec<crate::storage::PendingUploadMeta>, String> {
    let root = crate::storage::ariso_root()?;
    crate::storage::list_pending_uploads(&root)
}

/// Concatenate the given pending uploads (chronological key order) into a
/// single mp3, returned as raw bytes for re-upload. Bounded by MAX_AUDIO_BYTES.
#[tauri::command]
pub fn combine_pending_audio(
    created_at_keys: Vec<String>,
) -> Result<tauri::ipc::Response, String> {
    let root = crate::storage::ariso_root()?;
    let bytes = crate::storage::combine_pending_audio(&root, &created_at_keys, MAX_AUDIO_BYTES)?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Reveal a buffered pending upload in the OS file manager (Finder on macOS,
/// Explorer on Windows). If the mp3 is gone, still open `pending-uploads/`
/// itself so the button always lands the user in the right folder.
#[tauri::command]
pub fn reveal_pending_upload(app: tauri::AppHandle, created_at: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;

    let root = crate::storage::ariso_root()?;
    let audio = crate::storage::pending_audio_path(&root, &created_at)?;
    if audio.is_file() {
        return app
            .opener()
            .reveal_item_in_dir(&audio)
            .map_err(|e| e.to_string());
    }

    let dir = crate::storage::pending_uploads_dir(&root);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create pending-uploads dir: {e}"))?;
    app.opener()
        .open_path(dir.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// The buffer folder as actually resolved: `$HOME/.ariso` on macOS,
/// `%USERPROFILE%\.ariso` on Windows, or whatever `ARISO_ROOT` overrides it to.
/// The upload-failure recovery copy names this instead of guessing a POSIX
/// `~/...` path that is wrong on Windows and under the override.
#[tauri::command]
pub fn pending_uploads_path() -> Result<String, String> {
    let root = crate::storage::ariso_root()?;
    Ok(crate::storage::pending_uploads_dir(&root)
        .to_string_lossy()
        .into_owned())
}

/// Resolve a recording's directory under `<vault>/.oats/recordings/<id>`,
/// guarding against path traversal. Ids are normally sanitized timestamps
/// (e.g. `2026-06-02T14-30-05Z`), so the guard never rejects legitimate ids.
fn recording_dir(id: &str) -> Result<std::path::PathBuf, String> {
    // Reject ids that could escape the recordings dir. `:` is blocked too so a
    // Windows drive-relative form (e.g. `C:foo`) can never slip past the guard,
    // and a bare `.` is blocked because it resolves to the recordings root
    // itself — harmless for a read, but `delete_local_recording` would take the
    // whole directory with it.
    if id.is_empty()
        || id == "."
        || id.contains('/')
        || id.contains('\\')
        || id.contains(':')
        || id.contains("..")
    {
        return Err(format!("invalid recording id: {id}"));
    }
    let root = crate::vault::meta_root()?;
    Ok(crate::storage::recordings_dir(&root).join(id))
}

/// Map an openable file `kind` to its on-disk filename. Only `note` and
/// `transcript` are valid; anything else is an error.
fn note_or_transcript_filename(kind: &str) -> Result<&'static str, String> {
    match kind {
        "note" => Ok("ari-note.md"),
        "transcript" => Ok("transcript.md"),
        other => Err(format!("invalid recording file kind: {other}")),
    }
}

/// Upper bound on the audio we'll load into memory for playback. The whole file
/// is read into RAM and copied across IPC into a JS Blob, so this guards against
/// OOM on a corrupt or pathologically large file. ~1 GB is far above any real
/// meeting recording (mp3 at this app's bitrate is well under 1 MB/min).
const MAX_AUDIO_BYTES: u64 = 1024 * 1024 * 1024;

/// Resolve and read a recording's audio bytes. New recordings store audio in
/// the vault (`meta.audio_file` names the attachment); legacy recordings
/// (pre-vault, `audio_file: None`) keep it at `<recording_dir>/recording.mp3`.
/// Bounded by `MAX_AUDIO_BYTES` to avoid loading a pathologically large file.
fn read_recording_audio_bytes(id: &str) -> Result<Vec<u8>, String> {
    crate::storage::validate_recording_id(id)?;
    let dir = recording_dir(id)?;
    let meta = crate::storage::read_meta(&dir)?;
    let path = match meta.audio_file {
        Some(audio_file) => crate::vault::audio_path(&crate::vault::vault_root()?, &audio_file),
        None => dir.join("recording.mp3"),
    };
    let size = std::fs::metadata(&path)
        .map_err(|e| format!("read recording audio: {e}"))?
        .len();
    if size > MAX_AUDIO_BYTES {
        return Err(format!("recording audio too large to play: {size} bytes"));
    }
    std::fs::read(&path).map_err(|e| format!("read recording audio: {e}"))
}

/// Read the raw bytes of a recording's audio, returned as a raw binary IPC
/// response so the frontend can build a Blob URL for an `<audio>` element
/// (avoids JSON-array bloat from a `Vec<u8>` return).
#[tauri::command]
pub fn read_recording_audio(id: String) -> Result<tauri::ipc::Response, String> {
    Ok(tauri::ipc::Response::new(read_recording_audio_bytes(&id)?))
}

/// Meeting ids are numeric on the Ariso backend; rejecting anything else also
/// keeps the id from smuggling path segments into the URL below.
fn validate_meeting_id(id: &str) -> Result<(), String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("invalid meeting id: {id}"));
    }
    Ok(())
}

/// Clip transcript ids are `randomUUID()`s (or the sentinel `"legacy"`, which
/// callers route to the no-arg endpoint instead). Allow only ascii-alphanumerics
/// and dashes so a caller can't smuggle path segments or a query string into the
/// URL below.
fn validate_transcript_id(id: &str) -> Result<(), String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(format!("invalid transcript id: {id}"));
    }
    Ok(())
}

/// Build the meeting-audio URL, validating ids first. `None` transcript id →
/// the whole-meeting/legacy endpoint; `Some(id)` → the per-clip endpoint.
fn meeting_audio_url(
    base: &str,
    meeting_id: &str,
    transcript_id: Option<&str>,
) -> Result<String, String> {
    validate_meeting_id(meeting_id)?;
    match transcript_id {
        Some(tid) => {
            validate_transcript_id(tid)?;
            Ok(format!("{base}/meeting-notes/{meeting_id}/audio/{tid}"))
        }
        None => Ok(format!("{base}/meeting-notes/{meeting_id}/audio")),
    }
}

/// Fetch a meeting's recorded audio from the Ariso API as raw bytes (the
/// endpoint streams the file directly). Non-200 responses become an error
/// whose message is prefixed with the HTTP status so the frontend can map
/// 404 to a "no audio" state.
#[tauri::command]
pub async fn fetch_meeting_audio(
    app: tauri::AppHandle,
    meeting_id: String,
    transcript_id: Option<String>,
) -> Result<tauri::ipc::Response, String> {
    let url = meeting_audio_url(&api_base_url(), &meeting_id, transcript_id.as_deref())?;
    let token = get_session_token(&app).unwrap_or_default();
    let client = http_client();

    // Bound the request so a stalled upstream/TCP connection can't hang the
    // command indefinitely; reqwest's builder has no default timeout.
    let mut response = client
        .get(&url)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .timeout(std::time::Duration::from_secs(60))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("{status}: audio fetch failed"));
    }
    if let Some(len) = response.content_length() {
        if len > MAX_AUDIO_BYTES {
            return Err(format!("meeting audio too large to play: {len} bytes"));
        }
    }
    // Stream the body and enforce MAX_AUDIO_BYTES as we go — buffering the
    // whole response first can blow memory if content_length is absent or wrong.
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        let next_len = bytes.len() as u64 + chunk.len() as u64;
        if next_len > MAX_AUDIO_BYTES {
            return Err(format!("meeting audio too large to play: {next_len} bytes"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(tauri::ipc::Response::new(bytes))
}

/// Upper bound on a diarized speaker's voice sample. These are a few seconds of
/// one voice, cut server-side — orders of magnitude below a whole recording, so
/// this cap is deliberately much tighter than `MAX_AUDIO_BYTES`.
const MAX_VOICE_SAMPLE_BYTES: u64 = 16 * 1024 * 1024;

/// Build the voice-sample URL, validating the meeting id first. `speaker_index`
/// is a `u32` rather than a string precisely so it cannot carry a path segment
/// or a query string into the URL.
fn speaker_audio_url(
    base: &str,
    meeting_id: &str,
    speaker_index: u32,
) -> Result<String, String> {
    validate_meeting_id(meeting_id)?;
    Ok(format!(
        "{base}/meeting-notes/{meeting_id}/speakers/{speaker_index}/audio"
    ))
}

/// Fetch one diarized speaker's voice sample from the Ariso API as raw bytes.
/// Samples are stored per meeting and addressed by diarization index, so they
/// are playable before the speaker has been assigned to anyone.
///
/// Non-200 responses become an error prefixed with the HTTP status, so the
/// frontend can treat 404 ("no sample stored for this speaker") as an ordinary
/// empty state rather than a failure worth reporting.
#[tauri::command]
pub async fn fetch_speaker_audio(
    app: tauri::AppHandle,
    meeting_id: String,
    speaker_index: u32,
) -> Result<tauri::ipc::Response, String> {
    let url = speaker_audio_url(&api_base_url(), &meeting_id, speaker_index)?;
    let token = get_session_token(&app).unwrap_or_default();
    let client = http_client();

    let mut response = client
        .get(&url)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("{status}: voice sample fetch failed"));
    }
    if let Some(len) = response.content_length() {
        if len > MAX_VOICE_SAMPLE_BYTES {
            return Err(format!("voice sample too large to play: {len} bytes"));
        }
    }
    // Enforce the cap while streaming too: `content_length` is absent for a
    // chunked response and is not something we want to trust regardless.
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        let next_len = bytes.len() as u64 + chunk.len() as u64;
        if next_len > MAX_VOICE_SAMPLE_BYTES {
            return Err(format!("voice sample too large to play: {next_len} bytes"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(tauri::ipc::Response::new(bytes))
}

/// Upper bound on a note/transcript markdown file we'll read into memory for
/// in-app rendering. These are plain text; 16 MB is far above any real note or
/// transcript and just guards against a pathological/corrupt file.
const MAX_TEXT_BYTES: u64 = 16 * 1024 * 1024;

/// Read a recording's `ari-note.md` or `transcript.md` as UTF-8 so the
/// frontend can render it inline. Returns `Ok(None)` when the file doesn't
/// exist yet (a normal "not generated" state), distinct from a read error.
/// `kind` must be `"note"` or `"transcript"`.
#[tauri::command]
pub fn read_recording_file(id: String, kind: String) -> Result<Option<String>, String> {
    crate::storage::validate_recording_id(&id)?;
    if kind == "note" {
        // Vault note (new recordings) first, then legacy ~/.ariso/ari-note.md.
        if let Some(body) = crate::vault::read_note(&id)? {
            return Ok(Some(body));
        }
        let legacy = recording_dir(&id)?.join("ari-note.md");
        return match std::fs::read_to_string(&legacy) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("read recording file: {e}")),
        };
    }
    let filename = note_or_transcript_filename(&kind)?;
    let path = recording_dir(&id)?.join(filename);
    // Only a genuine "not found" means the file hasn't been generated yet;
    // surface permission/IO errors instead of masking them as `Ok(None)`.
    let size = match std::fs::metadata(&path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("read recording file: {e}")),
    };
    if size > MAX_TEXT_BYTES {
        return Err(format!("recording file too large to read: {size} bytes"));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("read recording file: {e}"))?;
    Ok(Some(text))
}

/// Open a recording's `ari-note.md` or `transcript.md` in the OS default app.
/// `kind` must be `"note"` or `"transcript"`.
#[tauri::command]
pub fn open_recording_file(app: tauri::AppHandle, id: String, kind: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;

    crate::storage::validate_recording_id(&id)?;
    if kind == "note" {
        let path = match crate::vault::find_note(&id)? {
            Some(p) => p,
            None => recording_dir(&id)?.join("ari-note.md"),
        };
        if !path.exists() {
            return Err(format!("recording file not found: {}", path.display()));
        }
        return app
            .opener()
            .open_path(path.to_string_lossy().into_owned(), None::<&str>)
            .map_err(|e| e.to_string());
    }

    let filename = note_or_transcript_filename(&kind)?;
    let path = recording_dir(&id)?.join(filename);
    if !path.exists() {
        return Err(format!("recording file not found: {}", path.display()));
    }
    app.opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Copy a recording's `ari-note.md` or `transcript.md` to a user-picked path.
/// The save-a-copy sibling of `open_recording_file`: same id/kind validation,
/// but the bytes land wherever the caller's save dialog pointed.
///
/// `kind` must be `"note"` or `"transcript"`; `dest` must be absolute. The
/// caller chooses *where* the bytes go but never *what* they are — the source
/// is always a file inside the vault, named by a validated recording id.
#[tauri::command]
pub fn copy_recording_file(id: String, kind: String, dest: String) -> Result<(), String> {
    crate::storage::validate_recording_id(&id)?;
    if !std::path::Path::new(&dest).is_absolute() {
        return Err("Destination path must be absolute.".to_string());
    }
    let src = if kind == "note" {
        // Mirror `open_recording_file`'s resolution: vault note (new
        // recordings) first, then the legacy `ari-note.md` fallback.
        match crate::vault::find_note(&id)? {
            Some(p) => p,
            None => recording_dir(&id)?.join("ari-note.md"),
        }
    } else {
        // Transcripts have no vault accessor; `recording_dir(id)/transcript.md`
        // is the single source of truth.
        recording_dir(&id)?.join(note_or_transcript_filename(&kind)?)
    };
    if !src.exists() {
        return Err(format!("recording file not found: {}", src.display()));
    }

    // `fs::copy(p, p)` opens the destination with truncate(true) on the same inode, so it
    // zeroes the file and still returns Ok(0) — saving onto the vault's own transcript.md
    // would destroy the only copy and report success. `is_same_file` (not a path
    // comparison) catches this whenever `src` and `dest` name the same file — symlinks,
    // hardlinks, and case-variant paths on case-insensitive filesystems included. In the
    // normal case `dest` doesn't exist yet, so it returns Err and the guard doesn't fire.
    if same_file::is_same_file(&src, &dest).unwrap_or(false) {
        return Err(
            "Pick a destination outside the vault — that path is the transcript itself."
                .to_string(),
        );
    }

    // Copy into a sibling temp file and rename it into place, rather than
    // `fs::copy(&src, &dest)` directly: that opens `dest` with O_TRUNC, so a
    // read or disk error partway through leaves `dest` empty or truncated
    // instead of preserving whatever was there before the export.
    let tmp = std::path::Path::new(&dest).with_extension("tmp");
    if let Err(e) = std::fs::copy(&src, &tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("copy export file: {e}"));
    }
    std::fs::rename(&tmp, &dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("finalize export file: {e}")
    })
}

/// Copy a recording's audio file to a user-picked path. The save-a-copy
/// sibling of `read_recording_audio`: same path resolution (vault attachment
/// for new recordings, legacy `recording.mp3` for old ones), but the bytes
/// land wherever the caller's save dialog pointed.
///
/// `dest` must be absolute. The caller chooses *where* the bytes go but
/// never *what* they are — the source is always the recording's audio file.
#[tauri::command]
pub fn copy_recording_audio(id: String, dest: String) -> Result<(), String> {
    crate::storage::validate_recording_id(&id)?;
    if !std::path::Path::new(&dest).is_absolute() {
        return Err("Destination path must be absolute.".to_string());
    }
    let dir = recording_dir(&id)?;
    let meta = crate::storage::read_meta(&dir)?;
    let src = match meta.audio_file {
        Some(audio_file) => {
            crate::vault::audio_path(&crate::vault::vault_root()?, &audio_file)
        }
        None => dir.join("recording.mp3"),
    };
    if !src.exists() {
        return Err(format!("recording audio not found: {}", src.display()));
    }

    // Same same-file guard as `copy_recording_file`: `fs::copy(p, p)` with
    // O_TRUNC would zero the source and report success.
    if same_file::is_same_file(&src, &dest).unwrap_or(false) {
        return Err(
            "Pick a destination outside the vault — that path is the audio itself."
                .to_string(),
        );
    }

    // Atomic write: copy to a `.tmp` sibling then rename into place, so a
    // partial write never clobbers whatever `dest` held before.
    let tmp = std::path::Path::new(&dest).with_extension("tmp");
    if let Err(e) = std::fs::copy(&src, &tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("copy audio file: {e}"));
    }
    std::fs::rename(&tmp, &dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("finalize audio file: {e}")
    })
}

/// Convert a web rect's top-left Y to an AppKit view's bottom-left Y.
/// `view_height` is the content view's height in points; `y`/`height` are the
/// button rect in CSS points (CSS px == AppKit points, so no DPR scaling).
#[cfg(target_os = "macos")]
fn flip_y(view_height: f64, y: f64, height: f64) -> f64 {
    view_height - (y + height)
}

/// Maximum local recording title length, in characters. Mirrors the frontend
/// limit (the UI validates first; this is defense in depth).
const MAX_TITLE_CHARS: usize = 40;

/// Rename a local recording by updating `title` in its `meta.json`. The folder
/// id stays immutable; serde_json escapes quotes/special characters natively.
///
/// Async, and holding the recording lock: a rename can land while a checkpoint
/// or a notes commit is mid-write, and a sync Tauri command runs on the main
/// thread — it must never block there on a lock held across STT.
#[tauri::command]
pub async fn rename_local_recording(id: String, title: String) -> Result<(), String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("title must not be empty".to_string());
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(format!("title must be {MAX_TITLE_CHARS} characters or fewer"));
    }
    let dir = recording_dir(&id)?;
    let _guard = crate::transcribe::get_recording_lock(&id).lock_owned().await;
    let mut meta = crate::storage::read_meta(&dir)?;
    meta.title = title.to_string();
    // A user rename makes the title intentional — never auto-retitle again.
    meta.title_is_default = false;
    // Propagate the rename into the vault: rename the note file + audio
    // attachment to match the new title (preserving the note body), and store
    // the new attachment name. Legacy recordings (no `audio_file`) have their
    // note/audio under `~/.ariso` with fixed names, so nothing to propagate.
    if let Some(old_audio_file) = meta.audio_file.clone() {
        let new_audio_file =
            crate::vault::rename_recording_artifacts(&id, &meta.created_at, &old_audio_file, title)?;
        meta.audio_file = Some(new_audio_file);
    }
    crate::storage::write_meta(&dir, &meta)
}

/// Maximum diarized-speaker label length, in characters. Generous next to
/// `MAX_TITLE_CHARS` (40): a label may hold a full name plus an email address.
const MAX_SPEAKER_LABEL_CHARS: usize = 60;

/// List a local recording's diarized speakers (id + current label), read from
/// `meta.json`. Empty for a recording with no diarized speech.
#[tauri::command]
pub fn list_local_speakers(id: String) -> Result<Vec<crate::storage::Participant>, String> {
    let dir = recording_dir(&id)?;
    Ok(crate::storage::read_meta(&dir)?.participants)
}

/// Rename one diarized speaker in a local recording: updates the label in
/// `meta.json` and `segments.json` (matched by stable `id`, never array
/// position — an appended clip shifts ids), then re-renders `transcript.md` so
/// the change is visible immediately.
///
/// Returns the re-rendered transcript so the caller can patch its in-memory
/// copy without a re-read round trip (mirrors `set_vault_task_done`).
///
/// Deliberately does NOT touch an already-generated `ari-note.md`: the label is
/// baked into LLM prose there, and a find/replace over generated text is far
/// more collision-prone than a document header. The existing "Regenerate notes"
/// action re-runs generation against the updated transcript.
///
/// Refuses while the recording is still `Recording`/`Transcribing`, or while AI
/// notes are `Pending` on an otherwise-`Done` recording — see the guard below
/// for why that is a correctness requirement, not a UX nicety.
///
/// Async, and holding the recording lock (mirrors `rename_local_recording`):
/// `transcribe::append_recording_core` reads meta/segments, then runs STT, and
/// only flips the target to `Transcribing` *after* STT returns — so the status
/// guard below can't see an append that is mid-STT, and a rename landing in
/// that window would be silently reverted by the append's stale in-memory
/// write-back. Taking the same lock the append path already holds across that
/// whole window serializes the two: whichever gets here first completes and
/// persists before the other reads `meta`.
#[tauri::command]
pub async fn rename_local_speaker(id: String, speaker_id: u32, label: String) -> Result<String, String> {
    let label = label.trim();
    if label.is_empty() {
        return Err("label must not be empty".to_string());
    }
    if label.chars().count() > MAX_SPEAKER_LABEL_CHARS {
        return Err(format!(
            "label must be {MAX_SPEAKER_LABEL_CHARS} characters or fewer"
        ));
    }
    // `render_markdown` writes the label into a YAML front-matter list and into
    // a `**label** [hh:mm:ss]` body header, neither of which survives a newline:
    // the frontend's `parseLocalTranscript` fails its HEADER regex on the broken
    // line and drops the *whole* Transcript tab back to raw markdown. The UI's
    // `<input type="text">` can't produce one, but invoke is a trust boundary.
    //
    // U+2028/U+2029 are checked explicitly because `char::is_control` covers
    // only the `Cc` category, while JavaScript counts both as line terminators
    // that its `.` never matches — so they break the HEADER regex exactly like
    // `\n` does, and a paste can carry them into the field.
    if label
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("label must not contain line breaks or control characters".to_string());
    }
    let dir = recording_dir(&id)?;
    let _guard = crate::transcribe::get_recording_lock(&id).lock_owned().await;
    let mut meta = crate::storage::read_meta(&dir)?;

    // This command is the first writer of `transcript.md` outside the
    // transcription pipeline, and the pipeline is not prepared for a second
    // one. Two concrete hazards, both of which this guard closes:
    //
    //  1. `transcribe::process_notes` snapshots `transcript.md` at start and
    //     discards its own LLM result if the file changed, assuming "a newer
    //     run owns the result". A rename changes the file without spawning a
    //     replacement run, so the notes run is silently destroyed and the
    //     recording is wedged at `NotesStatus::Pending` forever: no note, no
    //     `notes_error`, no Retry, no Regenerate — and `delete_local_recording`
    //     refuses `Pending`, so it can't even be removed from inside the app.
    //  2. `storage::write_atomic` uses a fixed temp path and (per its own doc
    //     comment) requires callers to serialize concurrent writers to a path.
    //     Rename is a new concurrent caller against the pipeline's writes.
    //
    // So: do not remove this as a mere UX nicety. It is what serializes rename
    // against the pipeline. Re-spawning notes generation instead would burn the
    // user's on-device LLM time on every rename, and the spec does not ask for
    // it — the stale note is reconciled by the existing "Regenerate notes".
    //
    // Same shape and wording as `delete_local_recording`'s guard, including
    // scoping the notes check to `Done`: a `Failed` recording never reached
    // notes generation, so checking it would make a failed transcription
    // permanently unrenamable.
    //
    // The clip-append path's STT window (`transcribe::append_recording_core`
    // reads meta/segments, then runs STT, and only flips status to
    // `Transcribing` *after* STT returns, so this status check alone can't see
    // it) is closed by the recording-lock guard above, not by this check.
    if matches!(
        meta.status,
        crate::storage::RecordingStatus::Recording | crate::storage::RecordingStatus::Transcribing
    ) {
        return Err(
            "this recording is still being processed — try again once it finishes".to_string(),
        );
    }
    if meta.status == crate::storage::RecordingStatus::Done {
        let has_note =
            dir.join("ari-note.md").is_file() || crate::vault::find_note(&id)?.is_some();
        let notes_status = crate::storage::derive_notes_status(
            has_note,
            meta.notes_error.as_deref(),
            meta.notes_in_progress,
        );
        if notes_status == crate::storage::NotesStatus::Pending {
            return Err(
                "AI notes are still generating for this recording — try again once they finish"
                    .to_string(),
            );
        }
    }

    let participant = meta
        .participants
        .iter_mut()
        .find(|p| p.id == speaker_id)
        .ok_or_else(|| format!("unknown speaker id: {speaker_id}"))?;
    participant.label = label.to_string();

    // `transcript.md` is a pure render of meta + segments, so a recording made
    // before `segments.json` existed can't be re-rendered here. Checked before
    // any write, so nothing is left half-applied.
    let mut segments = crate::storage::read_segments(&dir)?.ok_or_else(|| {
        "this recording predates structured transcripts and can't be renamed".to_string()
    })?;
    if let Some(p) = segments.participants.iter_mut().find(|p| p.id == speaker_id) {
        p.label = label.to_string();
    }
    // Segments before meta, deliberately. The clip-append path re-derives
    // `meta.participants` from `segments.json`
    // (`transcribe::append_recording_core`: read segments, append the clip's
    // participants, then `meta.participants = existing.participants`), so if
    // the process dies between these two writes the rename survives in
    // `segments.json` and a later append propagates it back into `meta.json` —
    // it self-heals toward what the user asked for. Meta-first would invert
    // that: the rename would live only in `meta.json` and the next append would
    // overwrite it from the un-renamed `segments.json`.
    crate::storage::write_segments(&dir, &segments)?;
    crate::storage::write_meta(&dir, &meta)?;

    let md = crate::storage::render_markdown(&meta, &segments.segments);
    crate::storage::write_transcript(&dir, &md)?;
    Ok(md)
}

/// Create a local recording's on-disk identity the moment capture starts, so
/// rename / status / list all work *during* the recording instead of only after
/// Stop. Before this, `meta.json` was written only by finalize, and a
/// mid-recording rename failed with "recording does not exist".
///
/// Idempotent and cheap to call unconditionally: when the recorder resolved an
/// append target (a prior `Done` recording inside the 5-minute window), that
/// directory already has a real `meta.json` and is left exactly as it is.
///
/// `title` comes from the frontend's `timestampTitle(createdAt)` — the same
/// string `LocalBackend.finalizeRecording` passes — so the row's label does not
/// change when the recording stops. It is clamped (not rejected) to
/// `MAX_TITLE_CHARS`: an over-long title is a cosmetic problem, and failing here
/// would cost the user their rename affordance for the whole session.
///
/// The stub's `status: Recording` deliberately fails
/// `storage::most_recent_appendable`'s `status == Done` check, so a recording
/// can never pick *itself* as an append target.
/// Write a capture-start `meta.json` stub (`status: Recording`) into `dir`.
/// Shared by `local_begin_recording` and `transcribe::checkpoint_core`, which
/// recreates the stub when the capture-start write failed.
pub fn write_recording_stub(
    dir: &std::path::Path,
    id: &str,
    created_at: &str,
    title: &str,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("create recording dir: {e}"))?;
    let trimmed = title.trim();
    let title: String = if trimmed.is_empty() {
        id.to_string()
    } else {
        trimmed.chars().take(MAX_TITLE_CHARS).collect()
    };
    let meta = crate::storage::RecordingMeta {
        id: id.to_string(),
        title,
        created_at: created_at.to_string(),
        duration_seconds: 0,
        status: crate::storage::RecordingStatus::Recording,
        language: None,
        participants: vec![],
        model_version: None,
        error: None,
        notes_error: None,
        last_clip_end_at: None,
        // Audio lands in the vault at finalize; there is nothing to point at yet.
        audio_file: None,
        notes_written: None,
        notes_in_progress: false,
        title_is_default: true,
        preview: None,
    notes_model: None,
    };
    crate::storage::write_meta(dir, &meta)
}

#[tauri::command]
pub fn local_begin_recording(
    id: String,
    created_at: String,
    title: String,
) -> Result<(), String> {
    // Rejects traversal ids before any path join (same guard as the note writers).
    let dir = recording_dir(&id)?;
    if crate::storage::read_meta(&dir).is_ok() {
        return Ok(()); // append target, or a re-entrant call: keep what's there
    }
    write_recording_stub(&dir, &id, &created_at, &title)
}

/// Permanently delete a local recording: its vault note and audio attachment,
/// then its own directory (`meta.json`, `transcript.md`, `segments.json`, the
/// user note, and any legacy `ari-note.md` / `recording.mp3`).
///
/// Refuses while the recording is still `Recording` or `Transcribing`, or
/// while AI notes are still `Pending` on an otherwise-`Done` recording: those
/// pipelines run in detached tasks that would re-create files underneath the
/// delete — and because `write_note` targets the vault root (which survives),
/// a deleted note could reappear in Obsidian with no library row pointing at
/// it. The UI hides the action in those states; this is defense in depth.
///
/// Vault artifacts go first on purpose. If that step fails nothing is lost and
/// the library row remains as a retry handle; if the directory removal fails
/// the row still remains, and a retry is idempotent. The reverse order could
/// orphan a vault note with no way to reach it from the UI.
#[tauri::command]
pub fn delete_local_recording(id: String) -> Result<(), String> {
    let dir = recording_dir(&id)?;
    let meta = crate::storage::read_meta(&dir)?;
    if matches!(
        meta.status,
        crate::storage::RecordingStatus::Recording | crate::storage::RecordingStatus::Transcribing
    ) {
        return Err("this recording is still being processed — try again once it finishes".to_string());
    }
    if meta.status == crate::storage::RecordingStatus::Done {
        // Same derivation as `local_recording_status`. A `Failed` recording
        // never reached notes generation, so this check is scoped to `Done` —
        // otherwise a failed transcription (no note, no notes_error) would
        // misread as notes-pending and become permanently undeletable.
        let has_note =
            dir.join("ari-note.md").is_file() || crate::vault::find_note(&id)?.is_some();
        let notes_status = crate::storage::derive_notes_status(
            has_note,
            meta.notes_error.as_deref(),
            meta.notes_in_progress,
        );
        if notes_status == crate::storage::NotesStatus::Pending {
            return Err(
                "AI notes are still generating for this recording — try again once they finish"
                    .to_string(),
            );
        }
    }
    crate::vault::delete_recording_artifacts(&id, meta.audio_file.as_deref())?;
    std::fs::remove_dir_all(&dir).map_err(|e| format!("delete recording files: {e}"))
}

/// Read the user-authored local note artifact used by the Library editor.
/// Missing notes return an empty string so a fresh recording can autosave into
/// `user-note.md` without affecting generated Overview content.
#[tauri::command]
pub fn read_recording_note(id: String) -> Result<String, String> {
    let path = recording_dir(&id)?.join("user-note.md");
    let size = match std::fs::metadata(&path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(format!("read recording note: {e}")),
    };
    if size > MAX_TEXT_BYTES {
        return Err(format!("recording note too large to read: {size} bytes"));
    }
    match std::fs::read_to_string(&path) {
        Ok(contents) => Ok(contents),
        Err(e) => Err(format!("read recording note: {e}")),
    }
}

/// Persist user-authored in-meeting notes to `user-note.md` beside the
/// recording. Generated meeting notes use `ari-note.md`, keeping Overview
/// visibility independent from My note autosaves.
#[tauri::command]
pub fn write_recording_note(id: String, markdown: String) -> Result<(), String> {
    let size = markdown.as_bytes().len() as u64;
    if size > MAX_TEXT_BYTES {
        return Err(format!("recording note too large to write: {size} bytes"));
    }
    let dir = recording_dir(&id)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("create recording note dir: {e}"))?;
    crate::storage::write_atomic(&dir.join("user-note.md"), markdown.as_bytes())
}

/// Read the user-authored My-note title sidecar (`user-note-title.txt`). Kept in
/// its own artifact beside `user-note.md` so the editable title round-trips
/// without touching the hand-written `meta` format. Missing files return an
/// empty string, matching `read_recording_note` for fresh recordings.
#[tauri::command]
pub fn read_recording_note_title(id: String) -> Result<String, String> {
    let path = recording_dir(&id)?.join("user-note-title.txt");
    match std::fs::read_to_string(&path) {
        Ok(contents) => Ok(contents),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("read recording note title: {e}")),
    }
}

/// Persist the user-authored My-note title to `user-note-title.txt` beside the
/// recording, mirroring `write_recording_note` so title and body share the same
/// autosave path.
#[tauri::command]
pub fn write_recording_note_title(id: String, title: String) -> Result<(), String> {
    let dir = recording_dir(&id)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("create recording note dir: {e}"))?;
    crate::storage::write_atomic(&dir.join("user-note-title.txt"), title.as_bytes())
}

/// Return the meeting id the active recording is attached to, if any. The
/// library window queries this on mount so it can re-select the attached
/// meeting after being closed/reopened mid-recording — the `recording://started`
/// event is one-shot and the new window would otherwise miss it.
#[tauri::command]
pub async fn get_active_recording_meeting_id(app: tauri::AppHandle) -> Option<i64> {
    app.state::<crate::recording_state::RecordingState>()
        .active_meeting_id()
}

#[tauri::command]
pub async fn create_library_window(app: tauri::AppHandle) -> Result<(), String> {
    open_library_window(&app)
}

/// Make the Meetings window visible and put it at the front of the user's
/// current workspace. The OS can reject foreground activation while a native
/// tray menu is still dismissing, so briefly enter the topmost band and retry
/// focus after the menu has had time to close. The window is then returned to
/// normal z-order; this is a raise operation, not permanent always-on-top.
fn present_library_window(win: &tauri::WebviewWindow) -> Result<(), String> {
    win.unminimize().map_err(|e| e.to_string())?;
    win.show().map_err(|e| e.to_string())?;

    let mut presentation_generation = LIBRARY_PRESENTATION_GENERATION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    win.set_always_on_top(true).map_err(|e| e.to_string())?;
    if let Err(error) = win.set_focus() {
        eprintln!("Initial Meetings window focus was deferred: {error}");
    }

    *presentation_generation = presentation_generation.wrapping_add(1);
    let generation = *presentation_generation;
    drop(presentation_generation);

    let win = win.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let presentation_generation = LIBRARY_PRESENTATION_GENERATION
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *presentation_generation != generation {
            // Superseded by a newer presentation call; let its own
            // deferred task own the cleanup instead.
            return;
        }
        if let Err(error) = win.set_focus() {
            eprintln!("Failed to focus Meetings window after tray dismissal: {error}");
        }
        if let Err(error) = win.set_always_on_top(false) {
            eprintln!("Failed to restore normal Meetings window z-order: {error}, retrying");
            if let Err(retry_error) = win.set_always_on_top(false) {
                eprintln!(
                    "Failed to restore normal Meetings window z-order after retry: {retry_error}"
                );
            }
        }
    });
    Ok(())
}

/// Open (or focus) the meetings library window. Shared by the
/// `create_library_window` command and the macOS dock-icon Reopen handler.
pub(crate) fn open_library_window(app: &tauri::AppHandle) -> Result<(), String> {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
    let _creation = LIBRARY_WINDOW_CREATION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // The library window has no hide-on-close handler, so it is destroyed on
    // close and recreated (with fresh data) on the next open. This branch only
    // fires if it is opened again while still visible — just focus it.
    if let Some(win) = app.get_webview_window("library") {
        return present_library_window(&win);
    }
    // Overlay title bar (with the native title hidden) lets the web content
    // extend under the traffic lights, so the in-app panel toggle can sit on
    // the same row, just to the right of them.
    #[cfg(target_os = "macos")]
    let builder = {
        // Under the macOS theme the window is transparent with the native
        // sidebar vibrancy; the page learns of it via ?material=sidebar.
        let sidebar = crate::window_style::library_uses_sidebar_material(
            crate::window_style::stored_theme(app).as_deref(),
        );
        let url = if sidebar { "/#/library?material=sidebar" } else { "/#/library" };
        let builder = WebviewWindowBuilder::new(app, "library", WebviewUrl::App(url.into()))
            .title("Meetings")
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
        if sidebar {
            use tauri::window::{Effect, EffectState, EffectsBuilder};
            builder.transparent(true).effects(
                EffectsBuilder::new()
                    .effect(Effect::Sidebar)
                    .state(EffectState::FollowsWindowActiveState)
                    .build(),
            )
        } else {
            builder
        }
    };
    // Tauri's overlay title-bar style is macOS-only. Its supported Windows
    // custom-titlebar path is an undecorated window plus webview controls;
    // shadow(true) restores the Windows 11 border, rounded corners and shadow.
    #[cfg(target_os = "windows")]
    let builder =
        WebviewWindowBuilder::new(app, "library", WebviewUrl::App("/#/library".into()))
            .title("Meetings")
            .decorations(false)
            .shadow(true);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let builder =
        WebviewWindowBuilder::new(app, "library", WebviewUrl::App("/#/library".into()))
            .title("Meetings");
    let win = builder
        .inner_size(900.0, 600.0)
        .resizable(true)
        .center()
        .skip_taskbar(true)
        .build()
        .map_err(|e| e.to_string())?;
    present_library_window(&win)
}

#[derive(serde::Deserialize)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct ShareAnchor {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Open the native macOS share sheet over `text`, anchored to the button rect
/// (`anchor`, in CSS points relative to the window's content view).
#[cfg(target_os = "macos")]
#[tauri::command]
pub fn share_text_native(
    window: tauri::WebviewWindow,
    text: String,
    anchor: ShareAnchor,
) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("nothing to share".to_string());
    }
    let window_for_main = window.clone();

    window
        .run_on_main_thread(move || {
            use objc2::rc::Retained;
            use objc2::runtime::AnyObject;
            use objc2::AnyThread;
            use objc2_app_kit::{NSSharingServicePicker, NSWindow};
            use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString};

            // SAFETY: ns_window() is fetched on the main thread immediately
            // before use, so the NSWindow* is valid for this closure's lifetime.
            // AppKit requires this to run on the main thread.
            unsafe {
                let ns_window_ptr = match window_for_main.ns_window() {
                    Ok(ptr) => ptr as *const NSWindow,
                    Err(_) => return,
                };
                let ns_window = &*ns_window_ptr;
                let Some(content_view) = ns_window.contentView() else {
                    return;
                };
                let view_height = content_view.bounds().size.height;

                let ns_text = NSString::from_str(&text);
                let item: Retained<AnyObject> = Retained::into_super(ns_text).into();
                let items = NSArray::from_retained_slice(&[item]);
                let picker = NSSharingServicePicker::initWithItems(
                    NSSharingServicePicker::alloc(),
                    &items,
                );

                let appkit_y = flip_y(view_height, anchor.y, anchor.height);
                let rect = NSRect::new(
                    NSPoint::new(anchor.x, appkit_y),
                    NSSize::new(anchor.width.max(1.0), anchor.height.max(1.0)),
                );
                picker.showRelativeToRect_ofView_preferredEdge(
                    rect,
                    &content_view,
                    NSRectEdge::MinY,
                );
            }
        })
        .map_err(|e| format!("run_on_main_thread: {e}"))
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
/// Keeps the IPC command registered on every desktop target while making the
/// unsupported boundary explicit. Capability-aware UI should hide this path;
/// the error remains defense in depth for stale or direct callers.
pub fn share_text_native(_text: String, _anchor: ShareAnchor) -> Result<(), String> {
    Err("native share is only supported on macOS".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_token_comes_from_its_own_cookie() {
        use reqwest::header::{HeaderMap, HeaderValue};
        let mut headers = HeaderMap::new();
        assert_eq!(session_token_from_cookies(&headers), None);
        headers.append("set-cookie", HeaderValue::from_static("session_expires=9; Path=/"));
        headers.append("set-cookie", HeaderValue::from_static("session_token=; Path=/"));
        assert_eq!(session_token_from_cookies(&headers), None);
        headers.append("set-cookie", HeaderValue::from_static("session_token=abc; HttpOnly"));
        assert_eq!(session_token_from_cookies(&headers).as_deref(), Some("abc"));
    }

    #[test]
    fn org_id_is_read_as_a_string_or_a_number() {
        assert_eq!(org_id_from_me(&serde_json::json!({ "org_id": "o1" })).as_deref(), Some("o1"));
        assert_eq!(org_id_from_me(&serde_json::json!({ "org_id": 7 })).as_deref(), Some("7"));
        assert_eq!(org_id_from_me(&serde_json::json!({ "org_id": "" })), None);
        assert_eq!(org_id_from_me(&serde_json::Value::Null), None);
    }

    /// Empty the process-wide sign-in slot, whoever owns the attempt in it.
    fn clear_sign_in_slot() {
        PENDING_SIGN_IN.lock().unwrap().take();
    }

    // A recording requested while the pill still holds the window slot is
    // dropped after the yield timeout. What the user is told about it must match
    // the state the pill is actually in (#320).
    #[test]
    fn yield_expiry_distinguishes_a_recording_pill_from_an_uploading_one() {
        assert_eq!(yield_expired_payload(true, Some(42))["reason"], "capturing");
        assert_eq!(yield_expired_payload(false, Some(42))["reason"], "uploading");
    }

    #[test]
    fn yield_expiry_names_the_meeting_holding_the_recorder() {
        assert_eq!(yield_expired_payload(false, Some(42))["meetingId"], 42);
    }

    #[test]
    fn yield_expiry_reports_an_ad_hoc_recording_with_no_meeting() {
        // Local ad-hoc recordings carry no meeting id; the frontend falls back
        // to unnamed copy rather than inventing one.
        assert!(yield_expired_payload(true, None)["meetingId"].is_null());
    }

    #[test]
    fn desktop_auth_redirect_encodes_port_and_nonce() {
        assert_eq!(
            desktop_auth_redirect(51234, "abc123"),
            "/desktop-auth?callback_port=51234&nonce=abc123"
        );
    }

    #[test]
    fn google_prepare_state_body_is_unchanged() {
        let redirect = "/desktop-auth?callback_port=51234&nonce=abc123";
        assert_eq!(
            SignInProvider::Google.prepare_state_body(redirect),
            serde_json::json!({
                "integration": "google-signin",
                "scopes": ["calendar-readonly"],
                "newUserSignupIntent": "personal_unless_domain_autojoin",
                "redirect": redirect,
            })
        );
    }

    #[test]
    fn microsoft_prepare_state_body_is_identity_only() {
        // The server ignores `scopes` for Microsoft sign-in; sending one would
        // suggest a Calendar grant that never happens.
        let redirect = "/desktop-auth?callback_port=51234&nonce=abc123";
        let body = SignInProvider::Microsoft.prepare_state_body(redirect);
        assert_eq!(
            body,
            serde_json::json!({
                "integration": "microsoft-signin",
                "newUserSignupIntent": "personal_unless_domain_autojoin",
                "redirect": redirect,
            })
        );
        assert!(body.get("scopes").is_none());
    }

    #[test]
    fn random_nonce_is_32_hex_chars_and_unique() {
        let a = random_nonce().unwrap();
        let b = random_nonce().unwrap();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn validate_browser_auth_url_allows_https_and_local_http_only() {
        let ok = |s: &str| validate_browser_auth_url(&Url::parse(s).unwrap());
        assert!(ok("https://accounts.google.com/o/oauth2/v2/auth?x=1").is_ok());
        assert!(ok("http://localhost:4000/oauth").is_ok());
        assert!(ok("http://127.0.0.1:4000/oauth").is_ok());
        assert!(ok("http://evil.example.com/oauth").is_err());
        assert!(ok("file:///etc/passwd").is_err());
    }

    #[test]
    fn sign_in_attempt_cancel_during_prepare_is_not_dropped() {
        let (id, _) = begin_sign_in_attempt(BrowserFlow::SignIn, "settings");
        assert!(sign_in_attempt_active(id));

        // Cancel arrives before the loopback listener task exists (still
        // awaiting prepare-state) — it must still find something to cancel
        // instead of silently no-oping.
        assert!(abort_pending_sign_in("settings").is_some());
        assert!(!sign_in_attempt_active(id));

        // A cancel with nothing pending is a no-op, not an error.
        assert!(abort_pending_sign_in("settings").is_none());
    }

    #[test]
    fn cancel_reports_the_flow_that_was_pending() {
        // Cancel must resolve the promise that is actually waiting: the two
        // flows listen on different events, so emitting an oauth-result over a
        // pending calendar connect would hang the frontend until the timeout.
        begin_sign_in_attempt(BrowserFlow::SignIn, "settings");
        assert_eq!(abort_pending_sign_in("settings"), Some(BrowserFlow::SignIn));

        begin_sign_in_attempt(BrowserFlow::CalendarConnect, "settings");
        assert_eq!(
            abort_pending_sign_in("settings"),
            Some(BrowserFlow::CalendarConnect)
        );

        assert_eq!(BrowserFlow::SignIn.result_event(), "oauth-result");
        assert_eq!(
            BrowserFlow::CalendarConnect.result_event(),
            "calendar-connect-result"
        );
    }

    #[test]
    fn retire_sign_in_attempt_only_clears_the_matching_slot() {
        let (id, _) = begin_sign_in_attempt(BrowserFlow::SignIn, "settings");

        // A superseded attempt's retire is a no-op — its slot is already gone
        // (or belongs to a newer attempt), so it must not clear the winner's
        // state or report success.
        let (superseded_id, _) = begin_sign_in_attempt(BrowserFlow::SignIn, "settings");
        assert!(!retire_sign_in_attempt(id));
        assert!(sign_in_attempt_active(superseded_id));

        // Retiring the current attempt clears it and reports true exactly
        // once; a second retire (e.g. a late cancel racing the emit) is a
        // no-op instead of clearing a newer attempt that took the slot.
        assert!(retire_sign_in_attempt(superseded_id));
        assert!(!sign_in_attempt_active(superseded_id));
        assert!(!retire_sign_in_attempt(superseded_id));
    }

    #[test]
    fn attempt_guard_retires_the_slot_when_the_prologue_fails() {
        // Every fallible step between begin and the listener task's spawn —
        // bind, prepare-state, URL validation, open_url — used to leave the
        // attempt parked in the slot, so a later cancel emitted a result for
        // a flow that had already failed.
        let id = {
            let (attempt, _) = SignInAttemptGuard::begin(BrowserFlow::CalendarConnect, "settings");
            let id = attempt.id();
            assert!(sign_in_attempt_active(id));
            id // guard drops here, as it would on an early `?` return
        };
        assert!(!sign_in_attempt_active(id));
        assert!(abort_pending_sign_in("settings").is_none());
    }

    #[test]
    fn released_attempt_survives_the_guard_going_out_of_scope() {
        // Once the listener task owns the attempt, the guard must keep its
        // hands off: retiring here would strand the frontend's waiter.
        let id = {
            let (attempt, _) = SignInAttemptGuard::begin(BrowserFlow::SignIn, "onboarding");
            attempt.release()
        };
        assert!(sign_in_attempt_active(id));
        assert_eq!(abort_pending_sign_in("onboarding"), Some(BrowserFlow::SignIn));
    }

    #[test]
    fn attempt_guard_drop_never_retires_a_newer_attempt() {
        // A superseded prologue failing late must not clear the winner's slot.
        let (stale, _) = SignInAttemptGuard::begin(BrowserFlow::SignIn, "onboarding");
        let (winner, _) = begin_sign_in_attempt(BrowserFlow::CalendarConnect, "settings");
        drop(stale);
        assert!(sign_in_attempt_active(winner));
        assert!(retire_sign_in_attempt(winner));
    }

    #[test]
    fn begin_sign_in_attempt_reports_the_attempt_it_supersedes() {
        // Start from an empty slot: the slot is process-wide.
        clear_sign_in_slot();

        let (_, prev) = begin_sign_in_attempt(BrowserFlow::SignIn, "onboarding");
        assert_eq!(prev, None);

        // Settings supersedes Onboarding's abandoned attempt. The caller needs
        // the previous flow and owner to tell that window it was canceled.
        let (_, prev) = begin_sign_in_attempt(BrowserFlow::SignIn, "settings");
        assert_eq!(prev, Some((BrowserFlow::SignIn, "onboarding".to_string())));

        // The Meetings window's popover can supersede Settings the same way.
        let (_, prev) = begin_sign_in_attempt(BrowserFlow::SignIn, "library");
        assert_eq!(prev, Some((BrowserFlow::SignIn, "settings".to_string())));

        let (attempt, prev) = SignInAttemptGuard::begin(BrowserFlow::CalendarConnect, "onboarding");
        assert_eq!(prev, Some((BrowserFlow::SignIn, "library".to_string())));
        drop(attempt);
        assert_eq!(abort_pending_sign_in("onboarding"), None);
    }

    #[test]
    fn abort_pending_sign_in_cancels_the_owners_attempt() {
        clear_sign_in_slot();
        let (id, _) = begin_sign_in_attempt(BrowserFlow::CalendarConnect, "settings");
        assert_eq!(
            abort_pending_sign_in("settings"),
            Some(BrowserFlow::CalendarConnect)
        );
        assert!(!sign_in_attempt_active(id));
        assert_eq!(abort_pending_sign_in("settings"), None);
    }

    #[test]
    fn abort_pending_sign_in_leaves_another_windows_attempt_running() {
        // Settings' stale Cancel must not abort the attempt the Meetings
        // window's popover started after superseding it.
        clear_sign_in_slot();
        let (id, _) = begin_sign_in_attempt(BrowserFlow::SignIn, "library");
        assert_eq!(abort_pending_sign_in("settings"), None);
        assert!(sign_in_attempt_active(id));

        assert_eq!(abort_pending_sign_in("library"), Some(BrowserFlow::SignIn));
        assert!(!sign_in_attempt_active(id));
    }

    #[test]
    fn superseded_notice_goes_to_a_different_owner() {
        assert_eq!(
            superseded_notice(
                Some((BrowserFlow::SignIn, "onboarding".to_string())),
                BrowserFlow::SignIn,
                "settings",
            ),
            Some((BrowserFlow::SignIn, "onboarding".to_string()))
        );
        assert_eq!(
            superseded_notice(
                Some((BrowserFlow::CalendarConnect, "onboarding".to_string())),
                BrowserFlow::SignIn,
                "settings",
            ),
            Some((BrowserFlow::CalendarConnect, "onboarding".to_string()))
        );
    }

    #[test]
    fn superseded_notice_goes_to_the_same_owner_for_a_different_flow() {
        // The previous flow listens on a different event, so the notice can't
        // reach the new attempt's listener.
        assert_eq!(
            superseded_notice(
                Some((BrowserFlow::CalendarConnect, "settings".to_string())),
                BrowserFlow::SignIn,
                "settings",
            ),
            Some((BrowserFlow::CalendarConnect, "settings".to_string()))
        );
    }

    #[test]
    fn superseded_notice_is_skipped_for_the_same_owner_and_flow() {
        // The window's new invocation already listens on the same event, so a
        // cancel there would resolve the new attempt's promise.
        assert_eq!(
            superseded_notice(
                Some((BrowserFlow::SignIn, "settings".to_string())),
                BrowserFlow::SignIn,
                "settings",
            ),
            None
        );
        assert_eq!(
            superseded_notice(None, BrowserFlow::SignIn, "settings"),
            None
        );
    }

    #[tokio::test]
    async fn sign_in_attempt_out_of_order_completion_supersedes_cleanly() {
        let (first_id, _) = begin_sign_in_attempt(BrowserFlow::SignIn, "settings");
        // A second attempt starts (e.g. the user retried) before the first's
        // prepare-state call returned, superseding it before it ever got a
        // listener handle.
        let (second_id, _) = begin_sign_in_attempt(BrowserFlow::SignIn, "settings");
        assert!(!sign_in_attempt_active(first_id));
        assert!(sign_in_attempt_active(second_id));

        // The first attempt's prepare-state call eventually resolves and
        // spawns its listener task anyway — attaching it must abort it
        // immediately rather than letting a superseded flow run unattended.
        let stale_handle =
            tauri::async_runtime::spawn(async {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            });
        attach_sign_in_handle(first_id, stale_handle);
        assert!(sign_in_attempt_active(second_id));

        // The second attempt's own listener task attaches normally.
        let handle = tauri::async_runtime::spawn(async {});
        attach_sign_in_handle(second_id, handle);
        assert!(sign_in_attempt_active(second_id));

        assert!(abort_pending_sign_in("settings").is_some());
        assert!(!sign_in_attempt_active(second_id));
    }

    #[test]
    fn parse_loopback_callback_extracts_token_and_nonce() {
        assert_eq!(
            parse_loopback_callback("GET /callback?token=tok123&nonce=n456 HTTP/1.1"),
            Some((LoopbackDelivery::Token("tok123".into()), "n456".into()))
        );
        // Percent-encoded values are decoded.
        assert_eq!(
            parse_loopback_callback("GET /callback?token=a%2Bb&nonce=n HTTP/1.1"),
            Some((LoopbackDelivery::Token("a+b".into()), "n".into()))
        );
    }

    #[test]
    fn parse_loopback_callback_accepts_token_less_status_delivery() {
        // The Workspace connect hop delivers no token, only a status marker.
        assert_eq!(
            parse_loopback_callback("GET /callback?status=connected&nonce=n456 HTTP/1.1"),
            Some((LoopbackDelivery::Status("connected".into()), "n456".into()))
        );
        // Granular consent lets the user untick Calendar and still complete.
        assert_eq!(
            parse_loopback_callback("GET /callback?status=no_calendar_scope&nonce=n HTTP/1.1"),
            Some((
                LoopbackDelivery::Status("no_calendar_scope".into()),
                "n".into()
            ))
        );
    }

    #[test]
    fn parse_loopback_callback_prefers_token_over_status() {
        // A status parameter must never downgrade a sign-in delivery into the
        // token-less path, or a forged status could strand the exchange.
        assert_eq!(
            parse_loopback_callback("GET /callback?token=tok&status=connected&nonce=n HTTP/1.1"),
            Some((LoopbackDelivery::Token("tok".into()), "n".into()))
        );
    }

    #[test]
    fn parse_loopback_callback_rejects_malformed_requests() {
        // Wrong method, wrong path, or missing/empty params never match.
        assert_eq!(parse_loopback_callback("POST /callback?token=t&nonce=n HTTP/1.1"), None);
        assert_eq!(parse_loopback_callback("GET /favicon.ico HTTP/1.1"), None);
        assert_eq!(parse_loopback_callback("GET /callback?token=t HTTP/1.1"), None);
        assert_eq!(parse_loopback_callback("GET /callback?nonce=n HTTP/1.1"), None);
        assert_eq!(parse_loopback_callback("GET /callback?token=&nonce=n HTTP/1.1"), None);
        // A status delivery still requires the nonce, and an empty status is
        // no more acceptable than an empty token.
        assert_eq!(parse_loopback_callback("GET /callback?status=connected HTTP/1.1"), None);
        assert_eq!(parse_loopback_callback("GET /callback?status=&nonce=n HTTP/1.1"), None);
        assert_eq!(parse_loopback_callback(""), None);
    }

    #[tokio::test]
    async fn accept_loopback_callback_ignores_forged_hits_and_returns_token() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let accept = tokio::spawn(async move {
            accept_loopback_callback(&listener, "goodnonce", BrowserFlow::SignIn, "main").await
        });

        let send = |req: String| async move {
            let mut conn = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            conn.write_all(req.as_bytes()).await.unwrap();
            let mut resp = String::new();
            conn.read_to_string(&mut resp).await.unwrap();
            resp
        };

        // A forged callback (wrong nonce) gets a 404 and must not consume the
        // listener; the real callback afterwards still succeeds.
        let forged = send("GET /callback?token=stolen&nonce=wrong HTTP/1.1\r\n\r\n".into()).await;
        assert!(forged.starts_with("HTTP/1.1 404"));

        let real = send("GET /callback?token=tok123&nonce=goodnonce HTTP/1.1\r\n\r\n".into()).await;
        assert!(real.starts_with("HTTP/1.1 200"));
        // The success page never echoes the token.
        assert!(!real.contains("tok123"));
        // Sign-in is the one flow whose page may claim a sign-in happened.
        assert!(real.contains("re signed in"));

        assert_eq!(
            accept.await.unwrap().unwrap(),
            LoopbackDelivery::Token("tok123".into())
        );
    }

    #[tokio::test]
    async fn accept_loopback_callback_returns_token_less_status_delivery() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let accept = tokio::spawn(async move {
            accept_loopback_callback(&listener, "goodnonce", BrowserFlow::CalendarConnect, "main")
                .await
        });

        let mut conn = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        conn.write_all(b"GET /callback?status=connected&nonce=goodnonce HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let mut resp = String::new();
        conn.read_to_string(&mut resp).await.unwrap();
        assert!(resp.starts_with("HTTP/1.1 200"));
        // The connect hop runs while the user is already signed in, so its page
        // must not report a sign-in, and it must stay neutral about the grant —
        // the browser lands here even when Calendar was left unticked.
        assert!(!resp.contains("signed in"));
        assert!(!resp.contains("Calendar"));
        assert!(resp.contains("You can close this tab"));

        assert_eq!(
            accept.await.unwrap().unwrap(),
            LoopbackDelivery::Status("connected".into())
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn callback_success_pages_hand_back_to_the_app_scheme() {
        let return_url = format!("{}://return", crate::deep_link::APP_URL_SCHEME);
        for flow in [BrowserFlow::SignIn, BrowserFlow::CalendarConnect] {
            let page = flow.callback_ok_response();
            // Redirects on load (the browser's "Open oats?" prompt)…
            assert!(page.contains(&format!("location.href=\"{return_url}\"")), "{flow:?}");
            // …with a link for a browser that blocks the automatic redirect.
            assert!(page.contains(&format!("href=\"{return_url}\"")), "{flow:?}");
        }
        assert!(!CALLBACK_NOT_FOUND_RESPONSE.contains("oats://"));
    }

    #[test]
    fn get_vault_dir_returns_resolved_path() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        crate::vault::clear_vault_override();
        assert_eq!(
            get_vault_dir().unwrap(),
            tmp.path().join("vault").to_string_lossy().into_owned()
        );
        crate::vault::set_vault_override(tmp.path().join("custom"));
        assert_eq!(
            get_vault_dir().unwrap(),
            tmp.path().join("custom").to_string_lossy().into_owned()
        );
        crate::vault::clear_vault_override();
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn set_vault_dir_rejects_relative_path() {
        // Relative paths are rejected before any app/store access, so no AppHandle
        // is needed to exercise this branch. Extract the validation into a helper.
        assert!(super::validate_vault_path("relative/dir").is_err());
        let absolute = tempfile::tempdir().unwrap();
        assert!(
            super::validate_vault_path(absolute.path().to_str().unwrap()).is_ok()
        );
    }

    #[test]
    fn waveform_url_appends_flags_with_correct_separators() {
        assert_eq!(waveform_url(None, false, None, false), "/#/waveform");
        assert_eq!(waveform_url(Some(42), false, None, false), "/#/waveform?meetingId=42");
        assert_eq!(waveform_url(None, true, None, false), "/#/waveform?auto=1");
        assert_eq!(waveform_url(Some(7), true, None, false), "/#/waveform?meetingId=7&auto=1");
        // Local continue: the append target id rides on the URL like the flags.
        assert_eq!(
            waveform_url(None, false, Some("2026-06-02T10-00-00Z"), false),
            "/#/waveform?localAppendId=2026-06-02T10-00-00Z"
        );
        assert_eq!(
            waveform_url(None, true, Some("abc"), false),
            "/#/waveform?localAppendId=abc&auto=1"
        );
    }

    #[test]
    fn waveform_url_appends_force_new_flag() {
        // force_new rides on the URL the same way localAppendId does.
        assert_eq!(waveform_url(None, false, None, true), "/#/waveform?forceNew=1");
        assert_eq!(waveform_url(None, true, None, true), "/#/waveform?forceNew=1&auto=1");
        // Both localAppendId and forceNew can theoretically be present (an
        // explicit continue still wins in finalize_core_with_target); the URL
        // just carries whatever flags it's given.
        assert_eq!(
            waveform_url(Some(7), false, Some("2026-06-02T10-00-00Z"), true),
            "/#/waveform?meetingId=7&localAppendId=2026-06-02T10-00-00Z&forceNew=1"
        );
    }

    #[test]
    fn note_or_transcript_filename_maps_known_kinds() {
        assert_eq!(note_or_transcript_filename("note").unwrap(), "ari-note.md");
        assert_eq!(
            note_or_transcript_filename("transcript").unwrap(),
            "transcript.md"
        );
    }

    #[test]
    fn note_or_transcript_filename_rejects_unknown_kind() {
        assert!(note_or_transcript_filename("").is_err());
        assert!(note_or_transcript_filename("audio").is_err());
        assert!(note_or_transcript_filename("note.md").is_err());
    }

    #[test]
    fn recording_dir_rejects_traversal_ids() {
        // These guards are pure (no env read), so no ARISO_ROOT needed.
        assert!(recording_dir("").is_err());
        assert!(recording_dir("..").is_err());
        assert!(recording_dir("../foo").is_err());
        assert!(recording_dir("a/b").is_err());
        assert!(recording_dir("a\\b").is_err());
        assert!(recording_dir("C:foo").is_err());
        assert!(recording_dir("foo/../bar").is_err());
        // "." slips past a `..`-only check but resolves to the recordings root
        // itself — which `delete_local_recording` would try to remove wholesale.
        assert!(recording_dir(".").is_err());
    }

    #[test]
    fn recording_dir_accepts_normal_id() {
        let tmp = tempfile::tempdir().unwrap();
        // `recording_dir` reads ARISO_ROOT; set it for this test. The other
        // `recording_dir` tests only exercise the pre-env guard branch, so
        // they don't depend on this value.
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        let dir = recording_dir(id).unwrap();
        assert_eq!(dir, crate::storage::recordings_dir(&crate::vault::meta_root().unwrap()).join(id));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn read_recording_file_note_prefers_vault_body() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T10-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.audio_file = Some("clip.mp3".into());
        crate::storage::write_meta(&dir, &meta).unwrap();
        crate::vault::write_note("2026-06-02 clip", &meta, "clip.mp3", "vault body").unwrap();

        assert_eq!(
            read_recording_file(id.into(), "note".into())
                .unwrap()
                .as_deref(),
            Some("vault body")
        );
        // Transcript still reads ~/.ariso.
        std::fs::write(dir.join("transcript.md"), b"tscript").unwrap();
        assert_eq!(
            read_recording_file(id.into(), "transcript".into())
                .unwrap()
                .as_deref(),
            Some("tscript")
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn read_recording_file_note_falls_back_to_legacy_file() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T11-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let meta = test_meta(id);
        crate::storage::write_meta(&dir, &meta).unwrap();
        // No vault note written; only the legacy on-disk file exists.
        std::fs::write(dir.join("ari-note.md"), b"legacy note").unwrap();

        assert_eq!(
            read_recording_file(id.into(), "note".into())
                .unwrap()
                .as_deref(),
            Some("legacy note")
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn read_recording_file_note_missing_returns_none() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T12-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let meta = test_meta(id);
        crate::storage::write_meta(&dir, &meta).unwrap();
        // Neither a vault note nor a legacy file exists yet.

        assert_eq!(read_recording_file(id.into(), "note".into()).unwrap(), None);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// The recovery copy in PendingUploads.vue renders this verbatim, so it has
    /// to be the real resolved folder rather than a POSIX-shaped `~/...` guess
    /// that is wrong on Windows and under the override.
    #[test]
    fn pending_uploads_path_reports_the_resolved_dir() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let path = pending_uploads_path().unwrap();

        assert_eq!(
            std::path::PathBuf::from(&path),
            tmp.path().join("pending-uploads")
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn list_vault_tasks_groups_tasks_by_recording() {
        // SAFETY: command tests run with --test-threads=1, so the process-wide
        // ARISO_ROOT mutation below has no concurrent writer.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        crate::vault::ensure_vault().unwrap();

        let mut meta = test_meta("2026-06-02T14-30-05Z");
        meta.title = "Standup".into();
        crate::vault::write_note(
            "2026-06-02 Standup",
            &meta,
            "2026-06-02 Standup.mp3",
            "## Action Items\n*   Ship the RFC\n*   Email legal\n",
        )
        .unwrap();

        let mut done = test_meta("2026-06-03T09-00-00Z");
        done.title = "Retro".into();
        crate::vault::write_note(
            "2026-06-03 Retro",
            &done,
            "2026-06-03 Retro.mp3",
            "## Action Items\n- [x] Nothing left ➕ 2026-06-03\n",
        )
        .unwrap();

        // Junk in the vault must be skipped, not fail the call.
        std::fs::write(crate::vault::vault_root().unwrap().join("scratch.md"), "no front-matter").unwrap();

        let groups = list_vault_tasks().unwrap();

        // Both recordings come back, sorted by id; done tasks are included so
        // the Todos view can show them under Completed.
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].oats_id, "2026-06-02T14-30-05Z");
        let texts: Vec<&str> = groups[0].tasks.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, vec!["Ship the RFC", "Email legal"]);
        assert!(groups[0].tasks.iter().all(|t| !t.done && t.line.is_some()));
        assert_eq!(groups[1].oats_id, "2026-06-03T09-00-00Z");
        assert_eq!(groups[1].tasks.len(), 1);
        assert!(groups[1].tasks[0].done);

        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn list_vault_tasks_is_empty_when_the_vault_has_no_notes() {
        // SAFETY: as above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        assert!(list_vault_tasks().unwrap().is_empty());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    fn test_meta(id: &str) -> crate::storage::RecordingMeta {
        crate::storage::RecordingMeta {
            id: id.into(),
            title: "Old".into(),
            created_at: "2026-06-02T14:30:05Z".into(),
            duration_seconds: 1,
            status: crate::storage::RecordingStatus::Done,
            language: None,
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: None,
            notes_written: None,
            notes_in_progress: false,
            title_is_default: false,
            preview: None,
        notes_model: None,
        }
    }

    #[tokio::test]
    async fn rename_clears_title_is_default() {
        // SAFETY: command tests run with --test-threads=1 (see plan conventions),
        // so the process-wide ARISO_ROOT mutation below has no concurrent writer.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&crate::vault::meta_root().unwrap(), id).unwrap();
        let mut meta = test_meta(id);
        meta.title_is_default = true;
        meta.audio_file = None; // legacy path: skip vault propagation
        crate::storage::write_meta(&dir, &meta).unwrap();

        rename_local_recording(id.to_string(), "My Real Title".to_string()).await.unwrap();

        let after = crate::storage::read_meta(&dir).unwrap();
        unsafe { std::env::remove_var("ARISO_ROOT"); }
        assert_eq!(after.title, "My Real Title");
        assert!(!after.title_is_default);
    }

    #[test]
    fn read_recording_audio_resolves_vault_then_legacy() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();

        // New recording: audio in the vault via meta.audio_file.
        let id_new = "2026-06-02T10-00-00Z";
        let dir_new = crate::storage::create_recording_dir(&root, id_new).unwrap();
        let mut meta_new = test_meta(id_new);
        meta_new.audio_file = Some("clip.mp3".into());
        crate::storage::write_meta(&dir_new, &meta_new).unwrap();
        crate::vault::write_audio("clip.mp3", b"newbytes").unwrap();
        assert_eq!(read_recording_audio_bytes(id_new).unwrap(), b"newbytes");
        // The public command wraps the same resolution logic; smoke-test it too.
        assert!(read_recording_audio(id_new.into()).is_ok());

        // Legacy recording: no audio_file, audio in ~/.ariso.
        let id_old = "2026-06-01T10-00-00Z";
        let dir_old = crate::storage::create_recording_dir(&root, id_old).unwrap();
        crate::storage::write_meta(&dir_old, &test_meta(id_old)).unwrap();
        std::fs::write(dir_old.join("recording.mp3"), b"oldbytes").unwrap();
        assert_eq!(read_recording_audio_bytes(id_old).unwrap(), b"oldbytes");
        assert!(read_recording_audio(id_old.into()).is_ok());

        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_recording_updates_title_in_meta() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&crate::vault::meta_root().unwrap(), id).unwrap();
        crate::storage::write_meta(&dir, &test_meta(id)).unwrap();

        // Quotes round-trip through meta.json (serde escapes them); whitespace
        // is trimmed before saving. Only `title` changes.
        rename_local_recording(id.to_string(), "  Team sync \"Q2\"  ".to_string()).await.unwrap();

        let meta = crate::storage::read_meta(&dir).unwrap();
        assert_eq!(meta.title, "Team sync \"Q2\"");
        assert_eq!(meta.created_at, "2026-06-02T14:30:05Z");
        assert_eq!(meta.status, crate::storage::RecordingStatus::Done);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_recording_propagates_to_vault() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1`.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&crate::vault::meta_root().unwrap(), id).unwrap();
        let mut meta = test_meta(id);
        meta.audio_file = Some("2026-06-02 Old.mp3".into());
        crate::storage::write_meta(&dir, &meta).unwrap();
        crate::vault::write_audio("2026-06-02 Old.mp3", b"aud").unwrap();
        crate::vault::write_note("2026-06-02 Old", &meta, "2026-06-02 Old.mp3", "kept body").unwrap();

        rename_local_recording(id.to_string(), "Q2 Sync".to_string()).await.unwrap();

        // meta.audio_file now points at the renamed attachment.
        let meta2 = crate::storage::read_meta(&dir).unwrap();
        assert_eq!(meta2.title, "Q2 Sync");
        assert_eq!(meta2.audio_file.as_deref(), Some("2026-06-02 Q2 Sync.mp3"));
        // Vault note + attachment renamed; old gone; body preserved; still found by oats_id.
        let root = crate::vault::vault_root().unwrap();
        assert!(crate::vault::audio_path(&root, "2026-06-02 Q2 Sync.mp3").is_file());
        assert!(!crate::vault::audio_path(&root, "2026-06-02 Old.mp3").exists());
        assert!(!crate::vault::note_path(&root, "2026-06-02 Old").exists());
        assert_eq!(crate::vault::read_note(id).unwrap().as_deref(), Some("kept body"));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_recording_rejects_empty_title() {
        // Validation runs before any filesystem access, so no ARISO_ROOT needed.
        assert!(rename_local_recording("any-id".to_string(), "".to_string()).await.is_err());
        assert!(rename_local_recording("any-id".to_string(), "   ".to_string()).await.is_err());
    }

    #[tokio::test]
    async fn rename_local_recording_rejects_over_limit_title_but_allows_40() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&crate::vault::meta_root().unwrap(), id).unwrap();
        crate::storage::write_meta(&dir, &test_meta(id)).unwrap();

        // 41 characters is rejected without touching the file.
        assert!(rename_local_recording(id.to_string(), "x".repeat(41)).await.is_err());
        assert_eq!(crate::storage::read_meta(&dir).unwrap().title, "Old");

        // Exactly 40 characters saves.
        rename_local_recording(id.to_string(), "x".repeat(40)).await.unwrap();
        assert_eq!(crate::storage::read_meta(&dir).unwrap().title, "x".repeat(40));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_recording_rejects_missing_recording() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let res = rename_local_recording("2026-06-02T14-30-05Z".to_string(), "New".to_string()).await;
        assert!(res.is_err());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn local_begin_recording_creates_a_recording_stub() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";

        local_begin_recording(
            id.to_string(),
            "2026-06-02T14:30:05.000Z".to_string(),
            "Tue Jun 2 @ 2:30PM".to_string(),
        )
        .unwrap();

        let meta = crate::storage::read_meta(&recording_dir(id).unwrap()).unwrap();
        assert_eq!(meta.id, id);
        assert_eq!(meta.title, "Tue Jun 2 @ 2:30PM");
        assert_eq!(meta.created_at, "2026-06-02T14:30:05.000Z");
        assert_eq!(meta.duration_seconds, 0);
        assert_eq!(meta.status, crate::storage::RecordingStatus::Recording);
        assert!(meta.title_is_default);
        assert_eq!(meta.audio_file, None);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// The 5-minute-window resolve can hand back a *prior* recording as the
    /// append target. That recording already has real content; the stub write
    /// must never overwrite it.
    #[test]
    fn local_begin_recording_leaves_an_existing_recording_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        let dir =
            crate::storage::create_recording_dir(&crate::vault::meta_root().unwrap(), id).unwrap();
        crate::storage::write_meta(&dir, &test_meta(id)).unwrap();

        local_begin_recording(
            id.to_string(),
            "2026-06-02T14:30:05.000Z".to_string(),
            "Replacement".to_string(),
        )
        .unwrap();

        let meta = crate::storage::read_meta(&dir).unwrap();
        assert_eq!(meta.title, "Old");
        assert_eq!(meta.status, crate::storage::RecordingStatus::Done);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn delete_local_recording_removes_dir_and_vault_artifacts() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&crate::vault::meta_root().unwrap(), id).unwrap();
        let mut meta = test_meta(id);
        meta.audio_file = Some("2026-06-02 Old.mp3".into());
        crate::storage::write_meta(&dir, &meta).unwrap();
        std::fs::write(dir.join("transcript.md"), b"transcript").unwrap();
        std::fs::write(dir.join("user-note.md"), b"my note").unwrap();
        crate::vault::write_audio("2026-06-02 Old.mp3", b"aud").unwrap();
        crate::vault::write_note("2026-06-02 Old", &meta, "2026-06-02 Old.mp3", "body").unwrap();

        delete_local_recording(id.to_string()).unwrap();

        assert!(!dir.exists(), "recording dir should be gone");
        let root = crate::vault::vault_root().unwrap();
        assert!(!crate::vault::note_path(&root, "2026-06-02 Old").exists());
        assert!(!crate::vault::audio_path(&root, "2026-06-02 Old.mp3").exists());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn delete_local_recording_handles_legacy_recording_without_audio_file() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&crate::vault::meta_root().unwrap(), id).unwrap();
        // Legacy recordings predate the vault: audio and note live in the
        // recording dir itself, and `meta.audio_file` is absent.
        crate::storage::write_meta(&dir, &test_meta(id)).unwrap();
        std::fs::write(dir.join("recording.mp3"), b"aud").unwrap();
        std::fs::write(dir.join("ari-note.md"), b"note").unwrap();

        delete_local_recording(id.to_string()).unwrap();

        assert!(!dir.exists(), "recording dir should be gone");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn delete_local_recording_refuses_while_still_in_flight() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        for status in [
            crate::storage::RecordingStatus::Recording,
            crate::storage::RecordingStatus::Transcribing,
        ] {
            let id = "2026-06-02T14-30-05Z";
            let dir = crate::storage::create_recording_dir(&root, id).unwrap();
            let mut meta = test_meta(id);
            meta.status = status;
            crate::storage::write_meta(&dir, &meta).unwrap();

            // Deleting mid-flight would let the in-progress finalize/STT task
            // re-create files (including a now-orphaned vault note).
            assert!(delete_local_recording(id.to_string()).is_err());
            assert!(dir.exists(), "recording must survive a refused delete");
            std::fs::remove_dir_all(&dir).unwrap();
        }
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn delete_local_recording_refuses_while_notes_are_pending() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        // `Done` with no note and no notes_error: the transcript finished but
        // the detached notes task hasn't written its outcome yet.
        crate::storage::write_meta(&dir, &test_meta(id)).unwrap();

        // A concurrent `process_notes` finishing here would recreate the vault
        // note out from under a delete that raced ahead of it.
        assert!(delete_local_recording(id.to_string()).is_err());
        assert!(dir.exists(), "recording must survive a refused delete");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn local_begin_recording_rejects_traversal_ids() {
        // The guard runs before any env read, so no ARISO_ROOT is needed.
        for id in ["", "..", "../foo", "a/b", "a\\b", "C:foo"] {
            assert!(
                local_begin_recording(
                    id.to_string(),
                    "2026-06-02T14:30:05.000Z".to_string(),
                    "T".to_string(),
                )
                .is_err(),
                "id {id:?} should be rejected"
            );
        }
    }

    /// The title round-trips through the frontend, so clamp it to the same
    /// limit `rename_local_recording` enforces rather than trusting it.
    #[test]
    fn local_begin_recording_clamps_an_over_long_title() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";

        local_begin_recording(
            id.to_string(),
            "2026-06-02T14:30:05.000Z".to_string(),
            "x".repeat(60),
        )
        .unwrap();

        let meta = crate::storage::read_meta(&recording_dir(id).unwrap()).unwrap();
        assert_eq!(meta.title, "x".repeat(MAX_TITLE_CHARS));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// The bug this whole feature exists to fix: before the stub, a rename
    /// during capture failed with "read meta: No such file or directory".
    #[tokio::test]
    async fn rename_local_recording_succeeds_on_a_stub() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        local_begin_recording(
            id.to_string(),
            "2026-06-02T14:30:05.000Z".to_string(),
            "Tue Jun 2 @ 2:30PM".to_string(),
        )
        .unwrap();

        rename_local_recording(id.to_string(), "Budget sync".to_string()).await.unwrap();

        let meta = crate::storage::read_meta(&recording_dir(id).unwrap()).unwrap();
        assert_eq!(meta.title, "Budget sync");
        assert!(!meta.title_is_default);
        // Still mid-capture: finalize has not run.
        assert_eq!(meta.status, crate::storage::RecordingStatus::Recording);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn delete_local_recording_allows_failed_transcription_with_no_note() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.status = crate::storage::RecordingStatus::Failed;
        crate::storage::write_meta(&dir, &meta).unwrap();

        // A failed transcription never reaches notes generation, so the
        // (has_note=false, notes_error=None) combination here must not be
        // misread as notes-pending.
        delete_local_recording(id.to_string()).unwrap();
        assert!(!dir.exists(), "recording dir should be gone");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn delete_local_recording_allows_pending_models_with_no_note() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.status = crate::storage::RecordingStatus::PendingModels;
        crate::storage::write_meta(&dir, &meta).unwrap();

        delete_local_recording(id.to_string()).unwrap();
        assert!(!dir.exists(), "recording dir should be gone");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn delete_local_recording_allows_notes_pending_on_model() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.status = crate::storage::RecordingStatus::Done;
        meta.notes_error = Some(crate::storage::MODELS_NOT_READY_NOTES_ERROR.to_string());
        crate::storage::write_meta(&dir, &meta).unwrap();

        // Waiting on the notes model is not "still being processed" — nothing is
        // mid-write, so delete must succeed, unlike the genuine NotesStatus::Pending
        // case covered by `delete_local_recording_refuses_while_notes_are_pending`.
        delete_local_recording(id.to_string()).unwrap();
        assert!(!dir.exists(), "recording dir should be gone");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn delete_local_recording_rejects_missing_recording() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: see above.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        assert!(delete_local_recording("2026-06-02T14-30-05Z".to_string()).is_err());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn delete_local_recording_rejects_traversal_id() {
        // Validation runs before any filesystem access, so no ARISO_ROOT needed.
        assert!(delete_local_recording("../../etc".to_string()).is_err());
        assert!(delete_local_recording("a/b".to_string()).is_err());
    }

    #[test]
    fn meeting_id_must_be_digits_only() {
        assert!(validate_meeting_id("123").is_ok());
        assert!(validate_meeting_id("").is_err());
        assert!(validate_meeting_id("12/audio").is_err());
        assert!(validate_meeting_id("abc").is_err());
        assert!(validate_meeting_id("12 ").is_err());
    }

    #[test]
    fn meeting_audio_url_builds_legacy_and_per_clip() {
        let base = "https://api.example.com";
        assert_eq!(
            meeting_audio_url(base, "42", None).unwrap(),
            "https://api.example.com/meeting-notes/42/audio"
        );
        assert_eq!(
            meeting_audio_url(base, "42", Some("3f8c1e2a-0000-4aaa-8bbb-1234567890ab")).unwrap(),
            "https://api.example.com/meeting-notes/42/audio/3f8c1e2a-0000-4aaa-8bbb-1234567890ab"
        );
    }

    #[test]
    fn speaker_audio_url_addresses_a_diarization_index() {
        let base = "https://api.example.com";
        assert_eq!(
            speaker_audio_url(base, "42", 0).unwrap(),
            "https://api.example.com/meeting-notes/42/speakers/0/audio"
        );
        assert_eq!(
            speaker_audio_url(base, "42", 7).unwrap(),
            "https://api.example.com/meeting-notes/42/speakers/7/audio"
        );
    }

    #[test]
    fn speaker_audio_url_rejects_a_non_numeric_meeting_id() {
        let base = "https://api.example.com";
        assert!(speaker_audio_url(base, "../secret", 0).is_err());
        assert!(speaker_audio_url(base, "42/audio", 0).is_err());
        assert!(speaker_audio_url(base, "", 0).is_err());
    }

    #[test]
    fn meeting_audio_url_rejects_injection() {
        let base = "https://api.example.com";
        assert!(meeting_audio_url(base, "42", Some("../secret")).is_err());
        assert!(meeting_audio_url(base, "42", Some("a/b")).is_err());
        assert!(meeting_audio_url(base, "42", Some("a?x=1")).is_err());
        assert!(meeting_audio_url(base, "not-numeric", None).is_err());
    }

    #[test]
    fn recording_note_roundtrips_markdown() {
        let tmp = tempfile::tempdir().unwrap();
        // Note commands resolve through ARISO_ROOT, so this test follows the
        // same serial test command requirement as the recording-dir tests.
        unsafe {
            std::env::set_var("ARISO_ROOT", tmp.path());
        }

        let id = "2026-06-02T14-30-05Z";
        std::fs::create_dir_all(crate::storage::recordings_dir(&crate::vault::meta_root().unwrap()).join(id)).unwrap();
        assert_eq!(read_recording_note(id.into()).unwrap(), "");
        write_recording_note(id.into(), "# Note\n- point".into()).unwrap();
        let saved = read_recording_note(id.into()).unwrap();
        assert_eq!(saved, "# Note\n- point");
        assert!(crate::storage::recordings_dir(&crate::vault::meta_root().unwrap()).join(id).join("user-note.md").is_file());

        unsafe {
            std::env::remove_var("ARISO_ROOT");
        }
    }

    #[test]
    fn recording_note_title_roundtrips() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe {
            std::env::set_var("ARISO_ROOT", tmp.path());
        }

        let id = "2026-06-02T14-30-05Z";
        std::fs::create_dir_all(crate::storage::recordings_dir(&crate::vault::meta_root().unwrap()).join(id)).unwrap();
        // Missing sidecar reads as empty so a fresh recording has no title yet.
        assert_eq!(read_recording_note_title(id.into()).unwrap(), "");
        write_recording_note_title(id.into(), "Kickoff sync".into()).unwrap();
        let saved = read_recording_note_title(id.into()).unwrap();
        assert_eq!(saved, "Kickoff sync");
        assert!(crate::storage::recordings_dir(&crate::vault::meta_root().unwrap())
            .join(id)
            .join("user-note-title.txt")
            .is_file());

        unsafe {
            std::env::remove_var("ARISO_ROOT");
        }
    }

    #[test]
    fn recording_note_read_rejects_oversized_file() {
        let tmp = tempfile::tempdir().unwrap();
        // Note commands resolve through ARISO_ROOT, so this test follows the
        // same serial test command requirement as the recording-dir tests.
        unsafe {
            std::env::set_var("ARISO_ROOT", tmp.path());
        }

        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::recordings_dir(&crate::vault::meta_root().unwrap()).join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let file = std::fs::File::create(dir.join("user-note.md")).unwrap();
        file.set_len(MAX_TEXT_BYTES + 1).unwrap();

        let err = read_recording_note(id.into()).unwrap_err();
        assert!(err.contains("recording note too large to read"));

        unsafe {
            std::env::remove_var("ARISO_ROOT");
        }
    }

    #[test]
    fn recording_note_write_rejects_oversized_markdown() {
        let tmp = tempfile::tempdir().unwrap();
        // Note commands resolve through ARISO_ROOT, so this test follows the
        // same serial test command requirement as the recording-dir tests.
        unsafe {
            std::env::set_var("ARISO_ROOT", tmp.path());
        }

        let id = "2026-06-02T14-30-05Z";
        let markdown = "x".repeat((MAX_TEXT_BYTES + 1) as usize);
        let err = write_recording_note(id.into(), markdown).unwrap_err();
        assert!(err.contains("recording note too large to write"));
        assert!(!crate::storage::recordings_dir(&crate::vault::meta_root().unwrap()).join(id).exists());

        unsafe {
            std::env::remove_var("ARISO_ROOT");
        }
    }

    #[test]
    fn local_recording_status_reports_derived_notes_status() {
        // SAFETY: command tests run with --test-threads=1 (see plan conventions),
        // so the process-wide ARISO_ROOT mutation below has no concurrent writer.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let id = "2026-06-02T14-30-05Z";
        let dir = crate::storage::create_recording_dir(&crate::vault::meta_root().unwrap(), id).unwrap();
        let mut meta = crate::storage::RecordingMeta {
            id: id.into(),
            title: "T".into(),
            created_at: "2026-06-02T14:30:05Z".into(),
            duration_seconds: 5,
            status: crate::storage::RecordingStatus::Done,
            language: None,
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: None,
            notes_written: None,
            notes_in_progress: false,
            title_is_default: false,
            preview: None,
        notes_model: None,
        };
        crate::storage::write_meta(&dir, &meta).unwrap();
        std::fs::write(dir.join("transcript.md"), b"t").unwrap();

        // Transcript present, note absent, no error -> notes pending.
        let view = local_recording_status(id.to_string()).unwrap();
        assert_eq!(view.status, crate::storage::RecordingStatus::Done);
        assert!(view.has_transcript);
        assert!(!view.has_note);
        assert_eq!(view.notes_status, crate::storage::NotesStatus::Pending);

        // Record a notes failure -> notes failed.
        meta.notes_error = Some("boom".into());
        crate::storage::write_meta(&dir, &meta).unwrap();
        let view = local_recording_status(id.to_string()).unwrap();
        assert_eq!(view.notes_status, crate::storage::NotesStatus::Failed);

        // Write the note file -> notes ready (note presence wins over the error).
        std::fs::write(dir.join("ari-note.md"), b"n").unwrap();
        let view = local_recording_status(id.to_string()).unwrap();
        assert!(view.has_note);
        assert_eq!(view.notes_status, crate::storage::NotesStatus::Ready);

        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn local_recording_status_rejects_bad_id() {
        assert!(local_recording_status("../escape".to_string()).is_err());
    }

    #[test]
    fn local_recording_status_reports_preview_progress() {
        // SAFETY: command tests run with --test-threads=1, so the process-wide
        // ARISO_ROOT mutation below has no concurrent writer.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T10-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.status = crate::storage::RecordingStatus::Recording;
        meta.notes_written = Some("2026-06-02T10:05:00Z".into());
        meta.preview = Some(crate::storage::PreviewState {
            bytes_ingested: 4096,
            duration_ms: 600_000,
            checkpoints: 3,
            notes_cursor: 12,
            last_error: None,
        });
        crate::storage::write_meta(&dir, &meta).unwrap();

        let view = local_recording_status(id.to_string()).unwrap();
        assert_eq!(view.preview_checkpoints, 3);
        assert_eq!(view.notes_written.as_deref(), Some("2026-06-02T10:05:00Z"));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn local_recording_status_reports_no_preview_for_an_ordinary_recording() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-03T10-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        crate::storage::write_meta(&dir, &test_meta(id)).unwrap();

        let view = local_recording_status(id.to_string()).unwrap();
        assert_eq!(view.preview_checkpoints, 0);
        assert_eq!(view.notes_written, None);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn list_local_recordings_marks_has_note_from_vault() {
        // SAFETY: command tests run with --test-threads=1 (see plan conventions),
        // so the process-wide ARISO_ROOT mutation below has no concurrent writer.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T10-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.audio_file = Some("clip.mp3".into());
        crate::storage::write_meta(&dir, &meta).unwrap();
        crate::vault::write_note("2026-06-02 clip", &meta, "clip.mp3", "b").unwrap();

        let list = list_local_recordings().unwrap();
        assert!(list.iter().find(|s| s.id == id).unwrap().has_note);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn list_local_recordings_vault_note_makes_notes_status_ready() {
        // SAFETY: command tests run with --test-threads=1 (see plan conventions),
        // so the process-wide ARISO_ROOT mutation below has no concurrent writer.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T10-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.audio_file = Some("clip.mp3".into());
        // A stale error from an earlier attempt: the vault note that exists now
        // must still win, exactly as `local_recording_status` reports it.
        meta.notes_error = Some("boom".into());
        crate::storage::write_meta(&dir, &meta).unwrap();
        crate::vault::write_note("2026-06-02 clip", &meta, "clip.mp3", "b").unwrap();

        let list = list_local_recordings().unwrap();
        assert_eq!(
            list.iter().find(|s| s.id == id).unwrap().notes_status,
            crate::storage::NotesStatus::Ready
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn list_local_recordings_keeps_pending_while_notes_are_in_flight() {
        // SAFETY: command tests run with --test-threads=1, so the process-wide
        // ARISO_ROOT mutation below has no concurrent writer.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T10-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.audio_file = Some("clip.mp3".into());
        // A preview note in the vault, with the final pass still running.
        meta.notes_in_progress = true;
        crate::storage::write_meta(&dir, &meta).unwrap();
        crate::vault::write_note("2026-06-02 clip", &meta, "clip.mp3", "preview").unwrap();

        let list = list_local_recordings().unwrap();
        let row = list.iter().find(|s| s.id == id).unwrap();
        assert!(row.has_note);
        assert_eq!(row.notes_status, crate::storage::NotesStatus::Pending);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn list_local_recordings_reflects_vault_audio_deletion() {
        // SAFETY: command tests run with --test-threads=1 (see plan conventions),
        // so the process-wide ARISO_ROOT mutation below has no concurrent writer.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-06-02T10-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.audio_file = Some("clip.mp3".into());
        crate::storage::write_meta(&dir, &meta).unwrap();
        // No attachment written yet: the vault attachment does not exist, so
        // has_audio must reflect that even though meta.audio_file is set.
        let list = list_local_recordings().unwrap();
        assert!(
            !list.iter().find(|s| s.id == id).unwrap().has_audio,
            "attachment missing ⇒ has_audio should be false"
        );

        // Write the attachment: has_audio should flip to true.
        crate::vault::write_audio("clip.mp3", b"bytes").unwrap();
        let list = list_local_recordings().unwrap();
        assert!(
            list.iter().find(|s| s.id == id).unwrap().has_audio,
            "attachment present ⇒ has_audio should be true"
        );

        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn copy_recording_file_copies_transcript_byte_for_byte() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-08-30T10-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        // Front-matter included: the export is a copy, not a re-render.
        let body = "---\ntitle: \"Weekly sync\"\n---\n\n**Speaker 1** [0:00]\nHello\n";
        std::fs::write(dir.join("transcript.md"), body).unwrap();

        let dest = tmp.path().join("exported.md");
        copy_recording_file(
            id.into(),
            "transcript".into(),
            dest.to_string_lossy().into_owned(),
        )
        .unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), body.as_bytes());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn copy_recording_file_refuses_to_copy_onto_the_source() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-08-30T12-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let body = "---\ntitle: \"T\"\n---\n\n**Speaker 1** [0:00]\nHello\n";
        let src = dir.join("transcript.md");
        std::fs::write(&src, body).unwrap();

        let err = copy_recording_file(
            id.into(),
            "transcript".into(),
            src.to_string_lossy().into_owned(),
        )
        .unwrap_err();

        assert!(err.contains("outside the vault"), "unexpected error: {err}");
        // The guard must fire BEFORE the copy — otherwise the file is already zeroed.
        assert_eq!(std::fs::read(&src).unwrap(), body.as_bytes());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn copy_recording_file_refuses_to_copy_onto_a_hardlink_of_the_source() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-08-30T13-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let body = "---\ntitle: \"T\"\n---\n\n**Speaker 1** [0:00]\nHello\n";
        let src = dir.join("transcript.md");
        std::fs::write(&src, body).unwrap();

        // A hardlink is a distinct path to the same inode, so `src.canonicalize() !=
        // dest.canonicalize()` — the old path-based guard would miss this and let
        // `fs::copy` truncate the shared inode. The file-identity check catches it.
        let hardlink = tmp.path().join("elsewhere.md");
        std::fs::hard_link(&src, &hardlink).unwrap();

        let err = copy_recording_file(
            id.into(),
            "transcript".into(),
            hardlink.to_string_lossy().into_owned(),
        )
        .unwrap_err();

        assert!(err.contains("outside the vault"), "unexpected error: {err}");
        // The guard must fire BEFORE the copy — otherwise the shared inode is zeroed.
        assert_eq!(std::fs::read(&src).unwrap(), body.as_bytes());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn copy_recording_file_rejects_relative_destination() {
        // The absolute-path guard runs before any vault lookup, so this branch
        // needs no ARISO_ROOT and touches no filesystem.
        let err = copy_recording_file(
            "2026-08-30T10-00-00Z".into(),
            "transcript".into(),
            "relative/export.md".into(),
        )
        .unwrap_err();
        assert!(err.contains("absolute"), "unexpected error: {err}");
    }

    #[test]
    fn copy_recording_file_errors_when_transcript_missing() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: env mutation requires `--test-threads=1` so no concurrent
        // env access races with these calls (same convention as transcribe).
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-08-30T11-00-00Z";
        crate::storage::create_recording_dir(&root, id).unwrap();

        let dest = tmp.path().join("exported.md");
        let err = copy_recording_file(
            id.into(),
            "transcript".into(),
            dest.to_string_lossy().into_owned(),
        )
        .unwrap_err();

        assert!(err.contains("recording file not found"), "unexpected error: {err}");
        assert!(!dest.exists(), "no file should be created when the source is missing");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn copy_recording_audio_copies_vault_audio_byte_for_byte() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-01T10-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.audio_file = Some("2026-09-01 Standup.mp3".into());
        crate::storage::write_meta(&dir, &meta).unwrap();
        let audio_bytes = b"RIFFWAVEFMT audio data";
        crate::vault::write_audio("2026-09-01 Standup.mp3", audio_bytes).unwrap();

        let dest = tmp.path().join("exported.mp3");
        copy_recording_audio(id.into(), dest.to_string_lossy().into_owned()).unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), audio_bytes);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn copy_recording_audio_copies_legacy_audio_byte_for_byte() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-01T11-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        // Legacy recording: no audio_file in meta.
        let meta = test_meta(id);
        crate::storage::write_meta(&dir, &meta).unwrap();
        let audio_bytes = b"legacy mp3 bytes";
        std::fs::write(dir.join("recording.mp3"), audio_bytes).unwrap();

        let dest = tmp.path().join("legacy-exported.mp3");
        copy_recording_audio(id.into(), dest.to_string_lossy().into_owned()).unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), audio_bytes);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn copy_recording_audio_refuses_to_copy_onto_the_source() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-01T12-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        // Legacy path so the src is inside the recording dir.
        let meta = test_meta(id);
        crate::storage::write_meta(&dir, &meta).unwrap();
        let audio_bytes = b"audio content";
        let src = dir.join("recording.mp3");
        std::fs::write(&src, audio_bytes).unwrap();

        let err = copy_recording_audio(
            id.into(),
            src.to_string_lossy().into_owned(),
        )
        .unwrap_err();

        assert!(err.contains("outside the vault"), "unexpected error: {err}");
        assert_eq!(std::fs::read(&src).unwrap(), audio_bytes);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn copy_recording_audio_rejects_relative_destination() {
        let err = copy_recording_audio(
            "2026-09-01T10-00-00Z".into(),
            "relative/exported.mp3".into(),
        )
        .unwrap_err();
        assert!(err.contains("absolute"), "unexpected error: {err}");
    }

    #[test]
    fn copy_recording_audio_errors_when_audio_missing() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-01T13-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        // Meta with no audio_file: legacy path expected at recording.mp3, but we
        // don't write that file.
        let meta = test_meta(id);
        crate::storage::write_meta(&dir, &meta).unwrap();

        let dest = tmp.path().join("exported.mp3");
        let err = copy_recording_audio(
            id.into(),
            dest.to_string_lossy().into_owned(),
        )
        .unwrap_err();

        assert!(err.contains("recording audio not found"), "unexpected error: {err}");
        assert!(!dest.exists(), "no file should be created when the source is missing");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// Mark a seeded recording's AI notes as finished, so it is past
    /// `rename_local_speaker`'s notes-pending guard. `derive_notes_status`
    /// reads a present `ari-note.md` as `Ready`, which is what a real recording
    /// looks like once `process_notes` has run.
    fn settle_notes(dir: &std::path::Path) {
        std::fs::write(dir.join("ari-note.md"), "# Notes\n\nSpeaker 2 said hi.\n").unwrap();
    }

    /// Build a local recording on disk with two diarized speakers, returning its
    /// directory. Mirrors what `local_finalize_recording` leaves behind once
    /// notes generation has finished (see `settle_notes`).
    fn seed_two_speaker_recording(root: &std::path::Path, id: &str) -> std::path::PathBuf {
        let dir = crate::storage::create_recording_dir(root, id).unwrap();
        let mut meta = test_meta(id);
        meta.participants = vec![
            crate::storage::Participant { id: 0, label: "Speaker 1".into() },
            crate::storage::Participant { id: 1, label: "Speaker 2".into() },
        ];
        let segments = crate::storage::SegmentsFile {
            language: Some("en".into()),
            participants: meta.participants.clone(),
            segments: vec![
                crate::storage::Segment { speaker: 0, text: "Hello there".into(), start: 0.0, end: 1.0 },
                crate::storage::Segment { speaker: 1, text: "Hi back".into(), start: 1.0, end: 2.0 },
            ],
        };
        crate::storage::write_segments(&dir, &segments).unwrap();
        crate::storage::write_meta(&dir, &meta).unwrap();
        let md = crate::storage::render_markdown(&meta, &segments.segments);
        crate::storage::write_transcript(&dir, &md).unwrap();
        settle_notes(&dir);
        dir
    }

    #[test]
    fn list_local_speakers_returns_meta_participants() {
        // SAFETY: command tests run with --test-threads=1, so the process-wide
        // ARISO_ROOT mutation below has no concurrent writer.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T10-00-00Z";
        seed_two_speaker_recording(&root, id);

        let speakers = list_local_speakers(id.into()).unwrap();
        assert_eq!(
            speakers,
            vec![
                crate::storage::Participant { id: 0, label: "Speaker 1".into() },
                crate::storage::Participant { id: 1, label: "Speaker 2".into() },
            ]
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn list_local_speakers_is_empty_without_diarized_speech() {
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T10-05-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        crate::storage::write_meta(&dir, &test_meta(id)).unwrap();

        assert!(list_local_speakers(id.into()).unwrap().is_empty());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_updates_meta_segments_and_transcript() {
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T11-00-00Z";
        let dir = seed_two_speaker_recording(&root, id);

        // Padding is trimmed, exactly like the title rename.
        let md = rename_local_speaker(id.into(), 1, "  Priya  ".into()).await.unwrap();

        // Returned markdown carries the new label and leaves the text alone.
        assert!(md.contains("**Priya** ["), "returned markdown missing new label: {md}");
        assert!(!md.contains("**Speaker 2**"), "old label still present: {md}");
        assert!(md.contains("**Speaker 1** ["), "unrelated speaker was renamed: {md}");
        assert!(md.contains("Hi back"), "segment text was altered: {md}");

        // ...and it is what landed on disk.
        assert_eq!(std::fs::read_to_string(dir.join("transcript.md")).unwrap(), md);

        let meta = crate::storage::read_meta(&dir).unwrap();
        assert_eq!(meta.participants[1].label, "Priya");
        assert_eq!(meta.participants[0].label, "Speaker 1");

        let segments = crate::storage::read_segments(&dir).unwrap().unwrap();
        assert_eq!(segments.participants[1].label, "Priya");
        assert_eq!(segments.participants[0].label, "Speaker 1");
        // The rename must not disturb the transcript itself.
        assert_eq!(segments.segments[1].text, "Hi back");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_matches_by_id_not_position() {
        // An appended clip shifts ids via `offset_participants`, so the list can
        // start at a non-zero id — indexing by position would rename the wrong voice.
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T11-15-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.participants = vec![
            crate::storage::Participant { id: 3, label: "Speaker 4".into() },
            crate::storage::Participant { id: 7, label: "Speaker 8".into() },
        ];
        let segments = crate::storage::SegmentsFile {
            language: None,
            participants: meta.participants.clone(),
            segments: vec![
                crate::storage::Segment { speaker: 3, text: "first".into(), start: 0.0, end: 1.0 },
                crate::storage::Segment { speaker: 7, text: "second".into(), start: 1.0, end: 2.0 },
            ],
        };
        crate::storage::write_segments(&dir, &segments).unwrap();
        crate::storage::write_meta(&dir, &meta).unwrap();
        settle_notes(&dir);

        rename_local_speaker(id.into(), 7, "Priya".into()).await.unwrap();

        let meta = crate::storage::read_meta(&dir).unwrap();
        assert_eq!(meta.participants[0].label, "Speaker 4");
        assert_eq!(meta.participants[1].label, "Priya");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_rejects_empty_and_overlong_labels_without_touching_disk() {
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T12-00-00Z";
        let dir = seed_two_speaker_recording(&root, id);
        let before = std::fs::read_to_string(dir.join("transcript.md")).unwrap();

        let err = rename_local_speaker(id.into(), 0, "   ".into()).await.unwrap_err();
        assert!(err.contains("must not be empty"), "unexpected error: {err}");

        // 61 chars — one past the limit. Counted in chars, not bytes.
        let long: String = "é".repeat(61);
        let err = rename_local_speaker(id.into(), 0, long).await.unwrap_err();
        assert!(err.contains("60 characters or fewer"), "unexpected error: {err}");

        // Exactly 60 is accepted.
        let ok: String = "é".repeat(60);
        rename_local_speaker(id.into(), 0, ok.clone()).await.unwrap();
        assert_eq!(crate::storage::read_meta(&dir).unwrap().participants[0].label, ok);

        // The two rejections left the pre-existing render untouched.
        assert!(before.contains("**Speaker 1**"));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_rejects_unknown_speaker_id() {
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T13-00-00Z";
        let dir = seed_two_speaker_recording(&root, id);

        let err = rename_local_speaker(id.into(), 99, "Priya".into()).await.unwrap_err();
        assert!(err.contains("unknown speaker id"), "unexpected error: {err}");
        assert!(!std::fs::read_to_string(dir.join("transcript.md")).unwrap().contains("Priya"));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_errors_when_segments_json_is_absent() {
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T14-00-00Z";
        let dir = crate::storage::create_recording_dir(&root, id).unwrap();
        let mut meta = test_meta(id);
        meta.participants = vec![crate::storage::Participant { id: 0, label: "Speaker 1".into() }];
        crate::storage::write_meta(&dir, &meta).unwrap();
        settle_notes(&dir);

        let err = rename_local_speaker(id.into(), 0, "Priya".into()).await.unwrap_err();
        assert!(err.contains("predates structured transcripts"), "unexpected error: {err}");
        // meta.json must be left alone — a half-applied rename is worse than none.
        assert_eq!(crate::storage::read_meta(&dir).unwrap().participants[0].label, "Speaker 1");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_escapes_quotes_in_front_matter() {
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T15-00-00Z";
        seed_two_speaker_recording(&root, id);

        let md = rename_local_speaker(id.into(), 0, "Priya \"P\" Rao".into()).await.unwrap();

        // The front-matter list is quoted, so the label's own quotes must be escaped
        // there; the body header prints the label literally.
        assert!(md.contains(r#"participants: ["Priya \"P\" Rao", "Speaker 2"]"#), "front matter: {md}");
        assert!(md.contains(r#"**Priya "P" Rao** ["#), "body header: {md}");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_rejects_control_characters() {
        // A newline breaks `**label** [hh:mm:ss]` across two lines, which fails
        // the frontend HEADER regex and drops the entire Transcript tab to raw
        // markdown. Not reachable from `<input type="text">`, but invoke is a
        // trust boundary.
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T16-00-00Z";
        let dir = seed_two_speaker_recording(&root, id);
        let before = std::fs::read_to_string(dir.join("transcript.md")).unwrap();

        // U+2028/U+2029 are not `Cc`, so `char::is_control` alone misses them —
        // but JavaScript treats them as line terminators, so they break the
        // frontend's HEADER regex just like `\n`.
        for bad in ["Pri\nya", "Pri\rya", "Pri\tya", "Pri\u{0}ya", "Pri\u{2028}ya", "Pri\u{2029}ya"] {
            let err = rename_local_speaker(id.into(), 0, bad.into()).await.unwrap_err();
            assert!(
                err.contains("control characters"),
                "unexpected error for {bad:?}: {err}"
            );
        }

        // Nothing was written: label, segments and the render are all untouched.
        assert_eq!(crate::storage::read_meta(&dir).unwrap().participants[0].label, "Speaker 1");
        assert_eq!(std::fs::read_to_string(dir.join("transcript.md")).unwrap(), before);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_rejects_while_ai_notes_are_pending() {
        // Regression: rewriting `transcript.md` mid-notes-run makes
        // `process_notes` discard its own result (it treats a changed
        // transcript as "a newer run owns this"), with no replacement run
        // spawned — wedging the recording at NotesStatus::Pending forever, with
        // no Retry, no Regenerate, and `delete_local_recording` refusing too.
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T17-00-00Z";
        let dir = seed_two_speaker_recording(&root, id);
        // Exactly what disk looks like while notes generate: status Done (the
        // transcript is up, the chip is showing), no `ari-note.md`, no
        // `notes_error` — i.e. `derive_notes_status` == Pending.
        std::fs::remove_file(dir.join("ari-note.md")).unwrap();
        let before = std::fs::read_to_string(dir.join("transcript.md")).unwrap();
        assert_eq!(
            local_recording_status(id.into()).unwrap().notes_status,
            crate::storage::NotesStatus::Pending
        );

        let err = rename_local_speaker(id.into(), 1, "Priya".into()).await.unwrap_err();
        assert!(err.contains("AI notes are still generating"), "unexpected error: {err}");

        // The pending notes run's input is intact, so it will still commit, and
        // nothing was half-applied to the other two files either.
        assert_eq!(std::fs::read_to_string(dir.join("transcript.md")).unwrap(), before);
        assert!(before.contains("**Speaker 2**"), "seed transcript: {before}");
        assert_eq!(crate::storage::read_meta(&dir).unwrap().participants[1].label, "Speaker 2");
        assert_eq!(
            crate::storage::read_segments(&dir).unwrap().unwrap().participants[1].label,
            "Speaker 2"
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_rejects_while_a_checkpointed_preview_note_is_in_flight() {
        // Regression: `derive_notes_status` outranks a present note with an
        // in-flight run (a checkpointed recording's on-disk note is only a
        // preview), but this guard once called it with just
        // (has_note, notes_error) — dropping `notes_in_progress` — so a preview
        // note made renames look safe to allow while the final notes pass was
        // still running and would overwrite the transcript's speaker labels.
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let id = "2026-09-15T17-30-00Z";
        let dir = seed_two_speaker_recording(&root, id);
        let mut meta = crate::storage::read_meta(&dir).unwrap();
        meta.notes_in_progress = true;
        crate::storage::write_meta(&dir, &meta).unwrap();
        assert_eq!(
            local_recording_status(id.into()).unwrap().notes_status,
            crate::storage::NotesStatus::Pending
        );

        let err = rename_local_speaker(id.into(), 1, "Priya".into()).await.unwrap_err();
        assert!(err.contains("AI notes are still generating"), "unexpected error: {err}");
        assert_eq!(crate::storage::read_meta(&dir).unwrap().participants[1].label, "Speaker 2");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_rejects_while_recording_or_transcribing() {
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();

        for (n, status) in [
            crate::storage::RecordingStatus::Recording,
            crate::storage::RecordingStatus::Transcribing,
        ]
        .into_iter()
        .enumerate()
        {
            let id = format!("2026-09-15T18-0{n}-00Z");
            let dir = seed_two_speaker_recording(&root, &id);
            let before = std::fs::read_to_string(dir.join("transcript.md")).unwrap();
            let mut meta = crate::storage::read_meta(&dir).unwrap();
            meta.status = status;
            crate::storage::write_meta(&dir, &meta).unwrap();

            let err = rename_local_speaker(id.clone(), 1, "Priya".into()).await.unwrap_err();
            assert!(err.contains("still being processed"), "unexpected error: {err}");
            assert_eq!(std::fs::read_to_string(dir.join("transcript.md")).unwrap(), before);
            assert_eq!(crate::storage::read_meta(&dir).unwrap().participants[1].label, "Speaker 2");
        }
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn rename_local_speaker_allows_a_failed_recording_and_a_failed_notes_run() {
        // The notes check is scoped to `Done` on purpose: a `Failed` recording
        // never reached notes generation, so treating its (absent note, absent
        // notes_error) as Pending would make it permanently unrenamable. A
        // recorded `notes_error` is likewise settled, not pending.
        // SAFETY: see above — --test-threads=1.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();

        let failed_id = "2026-09-15T19-00-00Z";
        let dir = seed_two_speaker_recording(&root, failed_id);
        std::fs::remove_file(dir.join("ari-note.md")).unwrap();
        let mut meta = crate::storage::read_meta(&dir).unwrap();
        meta.status = crate::storage::RecordingStatus::Failed;
        crate::storage::write_meta(&dir, &meta).unwrap();
        rename_local_speaker(failed_id.into(), 1, "Priya".into()).await.unwrap();
        assert_eq!(crate::storage::read_meta(&dir).unwrap().participants[1].label, "Priya");

        let errored_id = "2026-09-15T19-05-00Z";
        let dir = seed_two_speaker_recording(&root, errored_id);
        std::fs::remove_file(dir.join("ari-note.md")).unwrap();
        let mut meta = crate::storage::read_meta(&dir).unwrap();
        meta.notes_error = Some("notes generation produced empty output".into());
        crate::storage::write_meta(&dir, &meta).unwrap();
        rename_local_speaker(errored_id.into(), 1, "Priya".into()).await.unwrap();
        assert_eq!(crate::storage::read_meta(&dir).unwrap().participants[1].label, "Priya");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod share_tests {
    use super::flip_y;
    #[test]
    fn flips_web_top_left_to_appkit_bottom_left() {
        // view 600 tall, button at css-y=40 height=32 -> appkit-y = 600-(40+32)=528
        assert_eq!(flip_y(600.0, 40.0, 32.0), 528.0);
    }
}
