//! Meeting-prep notification orchestrator (native).
//!
//! The Pusher connection lives here in the Rust process — NOT in a webview —
//! because macOS suspends hidden/occluded webviews, which froze the old
//! JS-based listener and dropped events. The native process is never
//! suspended, so the connection stays alive in the background.
//!
//! Reliability: realtime delivery is best-effort (Pusher does not redeliver to
//! disconnected clients), so on every (re)subscribe we also run a catch-up
//! fetch of the inbox and surface any meeting-prep we haven't notified yet.
//!
//! Ariso only sends that event when the user has it deliver each prep before
//! its meeting, so oats also checks today's meetings itself and raises a prep
//! ten minutes ahead (`notify_due_preps`). Whether a prep notification shows
//! is up to oats's own toggle, not the user's Ariso delivery setting.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_store::StoreExt;
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message;

use crate::commands::{
    api_base_url, clear_session_token, get_session_token, http_client, PUSHER_CLUSTER, PUSHER_KEY,
};

const SETTINGS_PATH: &str = "settings.json";
const ENABLED_KEY: &str = "meetingNotificationsEnabled";
const MEETING_PREP_SOURCE: &str = "meeting_prep";

/// The Pusher event the API fires when an inbox message finishes generating.
/// It is a generic inbox signal — `source` says what kind of message it is, so
/// we act only on `meeting_prep` and ignore every other source.
const INBOX_MESSAGE_READY_EVENT: &str = "inbox-message-ready";

/// Notification identifiers carry this scheme + the prep id, so the click
/// delegate can route back into the app instead of opening the web app.
const PREP_LINK_SCHEME: &str = "oats-prep://";

/// Emitted to the library window when a prep notification is clicked. The id
/// itself travels through `take_pending_meeting_prep` (not the payload) so a
/// window that is still booting can pick it up on mount.
const PREP_OPEN_EVENT: &str = "meeting-prep://open";

/// Hard cap on a single websocket handshake. Without this a hung TCP/TLS
/// connect can stall the orchestrator past the point where run_loop's
/// reconnect/backoff could otherwise recover.
const WS_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Per-HTTP-request cap covering both `.send()` and body decode. Same reason as
/// the WS timeout; reqwest's builder isn't configured with a request timeout
/// (see `commands::http_client`).
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

/// How far ahead of a meeting oats raises its prep notification on its own.
/// Matches Ariso's default lead for virtual meetings, so a per-meeting Ariso
/// delivery and this check land together and `seen` keeps it to one banner.
const PREP_LEAD_MS: i64 = 10 * 60_000;

/// How often oats looks at today's meetings for a prep that's due.
const PREP_CHECK_INTERVAL: Duration = Duration::from_secs(60);

/// Errors raised by the session-bound HTTP/WS calls. `Auth` means the server
/// rejected the stored session (401/403) — distinct because it requires
/// tearing down the orchestrator instead of retrying.
enum SessionError {
    Auth,
    Other(String),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Auth => f.write_str("session invalid (auth rejected)"),
            Self::Other(e) => f.write_str(e),
        }
    }
}

/// Holds the handle to the running orchestrator task (if any).
#[derive(Default)]
pub struct NotificationManager {
    handle: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

impl NotificationManager {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Whether the user has notifications enabled (defaults to true).
fn notifications_enabled(app: &AppHandle) -> bool {
    match app.store(SETTINGS_PATH) {
        Ok(store) => !matches!(store.get(ENABLED_KEY), Some(Value::Bool(false))),
        Err(_) => true,
    }
}

/// Start the orchestrator if the user is signed in and notifications are
/// enabled; otherwise stop it. Safe to call repeatedly (sign-in/out, toggle).
pub async fn sync(app: &AppHandle) {
    let desired = notifications_enabled(app) && get_session_token(app).is_some();
    if !desired {
        stop(app);
        return;
    }
    let mgr = app.state::<NotificationManager>();
    let mut guard = mgr.handle.lock().unwrap();
    // The task loops forever and is only removed via `stop()` (abort), so a
    // present handle means it's already running.
    if guard.is_some() {
        return;
    }
    let app = app.clone();
    *guard = Some(tauri::async_runtime::spawn(async move {
        run_loop(app).await;
    }));
}

/// Stop and tear down the orchestrator task.
pub fn stop(app: &AppHandle) {
    let mgr = app.state::<NotificationManager>();
    let mut guard = mgr.handle.lock().unwrap();
    if let Some(handle) = guard.take() {
        handle.abort();
    }
}

/// Supervisor loop: (re)connect with exponential backoff until the session is
/// invalidated. A `seen` set (shared across reconnects) dedupes notifications
/// between the realtime path and the catch-up fetch. It starts from the preps
/// oats has already shown (`load_shown`), so a restart doesn't repeat them.
///
/// On `SessionError::Auth` the loop exits: the stored token is cleared, the
/// orchestrator handle is reset, and we wait for the next sign-in (a
/// `SYNC_EVENT` broadcast) to call `sync()` and re-spawn us. Without this
/// the loop would reauth every 1–30s forever against a server that has
/// already invalidated the session.
async fn run_loop(app: AppHandle) {
    let mut backoff = 1u64;
    let mut seen: HashSet<i64> = load_shown(&app);
    // First successful subscribe seeds `seen` with the current inbox WITHOUT
    // notifying, so launch doesn't replay every old prep as a banner.
    let mut first = true;
    loop {
        match run_session(&app, &mut seen, &mut first).await {
            Ok(()) => backoff = 1,
            Err(SessionError::Auth) => {
                eprintln!(
                    "meeting-notifications: session invalid; clearing token and stopping orchestrator"
                );
                let _ = clear_session_token(&app);
                break;
            }
            Err(SessionError::Other(e)) => {
                eprintln!("meeting-notifications: session error: {e}");
            }
        }
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(30);
    }
    // Reset the manager handle so a future `sync()` (e.g. after sign-in) can
    // spawn us again. Without this the `guard.is_some()` early-return in
    // `sync()` would keep the orchestrator off until app restart.
    let mgr = app.state::<NotificationManager>();
    let mut guard = mgr.handle.lock().unwrap();
    *guard = None;
}

/// One connection lifecycle: connect → auth → subscribe → read until close.
async fn run_session(
    app: &AppHandle,
    seen: &mut HashSet<i64>,
    first: &mut bool,
) -> Result<(), SessionError> {
    let (org_id, user_id) = fetch_me(app).await?;
    let channel = format!("private-{org_id}-{user_id}");

    let url = format!(
        "wss://ws-{PUSHER_CLUSTER}.pusher.com/app/{PUSHER_KEY}?protocol=7&client=ariso-desktop&version=0.2.1"
    );
    let (ws, _) = tokio::time::timeout(WS_CONNECT_TIMEOUT, tokio_tungstenite::connect_async(&url))
        .await
        .map_err(|_| SessionError::Other("connect: timed out".into()))?
        .map_err(|e| SessionError::Other(format!("connect: {e}")))?;
    let (mut write, mut read) = ws.split();

    // Application-level keepalive so a dead connection is detected promptly.
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    let mut prep_check = tokio::time::interval(PREP_CHECK_INTERVAL);
    prep_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            maybe_msg = read.next() => {
                let msg = match maybe_msg {
                    Some(Ok(m)) => m,
                    Some(Err(e)) => return Err(SessionError::Other(format!("read: {e}"))),
                    None => return Ok(()),
                };
                let text = match msg {
                    Message::Text(t) => t.to_string(),
                    Message::Ping(p) => { let _ = write.send(Message::Pong(p)).await; continue; }
                    Message::Close(_) => return Ok(()),
                    _ => continue,
                };
                handle_message(app, &mut write, &channel, &text, seen, first).await?;
            }
            _ = ping.tick() => {
                let _ = write
                    .send(Message::text(r#"{"event":"pusher:ping","data":"{}"}"#))
                    .await;
            }
            // Wait for the first catch-up to seed `seen`, so a prep Ariso
            // already delivered before launch isn't announced again.
            _ = prep_check.tick(), if !*first => {
                notify_due_preps(app, seen).await?;
            }
        }
    }
}

type WsWrite = futures_util::stream::SplitSink<
    tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    Message,
>;

async fn handle_message(
    app: &AppHandle,
    write: &mut WsWrite,
    channel: &str,
    text: &str,
    seen: &mut HashSet<i64>,
    first: &mut bool,
) -> Result<(), SessionError> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let event = v.get("event").and_then(Value::as_str).unwrap_or("");

    match event {
        "pusher:connection_established" => {
            let socket_id = inner_json(&v)
                .get("socket_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let auth = pusher_auth(app, &socket_id, channel).await?;
            let sub = json!({
                "event": "pusher:subscribe",
                "data": { "channel": channel, "auth": auth }
            });
            write
                .send(Message::text(sub.to_string()))
                .await
                .map_err(|e| SessionError::Other(format!("subscribe send: {e}")))?;
        }
        "pusher:ping" => {
            let _ = write
                .send(Message::text(r#"{"event":"pusher:pong","data":"{}"}"#))
                .await;
        }
        "pusher:error" => eprintln!("meeting-notifications: pusher error: {text}"),
        "pusher_internal:subscription_succeeded" => {
            catch_up(app, seen, *first).await?;
            *first = false;
        }
        INBOX_MESSAGE_READY_EVENT => {
            if let Some(prep_id) = meeting_prep_id_from_event(&inner_json(&v)) {
                handle_prep(app, prep_id, seen).await?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Pusher wraps payloads as a JSON-encoded string in `data`; decode it. Falls
/// back to treating `data` as an object if it's already one.
fn inner_json(v: &Value) -> Value {
    match v.get("data") {
        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(Value::Null),
        Some(other) => other.clone(),
        None => Value::Null,
    }
}

/// Pure selector (testable): the meeting-prep id carried by an
/// `inbox-message-ready` payload — `{ source, sourceId }`. Returns None for any
/// other source, so unrelated inbox messages never raise a prep notification.
/// `sourceId` may arrive as a number or a numeric string.
fn meeting_prep_id_from_event(data: &Value) -> Option<i64> {
    let source = data.get("source").and_then(Value::as_str)?;
    if source != MEETING_PREP_SOURCE {
        return None;
    }
    parse_id(data.get("sourceId"))
}

/// GET /auth/me → (org_id, user_id) for the channel name. Both fields may come
/// back as either a JSON string or number, so coerce to string either way.
async fn fetch_me(app: &AppHandle) -> Result<(String, String), SessionError> {
    let token = get_session_token(app).ok_or(SessionError::Auth)?;
    let v: Value = tokio::time::timeout(HTTP_TIMEOUT, async {
        let resp = http_client()
            .get(format!("{}/auth/me", api_base_url()))
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(CONTENT_TYPE, "application/json")
            .send()
            .await
            .map_err(|e| SessionError::Other(e.to_string()))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN
        {
            return Err(SessionError::Auth);
        }
        if !status.is_success() {
            return Err(SessionError::Other(format!(
                "/auth/me returned {}",
                status.as_u16()
            )));
        }
        resp.json::<Value>()
            .await
            .map_err(|e| SessionError::Other(e.to_string()))
    })
    .await
    .map_err(|_| SessionError::Other("/auth/me timed out".into()))??;
    crate::commands::remember_session_org(app, &token, &v);
    let org_id =
        value_to_string(v.get("org_id")).ok_or_else(|| SessionError::Other("missing org_id".into()))?;
    let user_id =
        value_to_string(v.get("id")).ok_or_else(|| SessionError::Other("missing id".into()))?;
    Ok((org_id, user_id))
}

/// Coerce a JSON string or number to a String (for channel-name building).
fn value_to_string(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// POST /pusher/auth { socketId, channelName } → auth signature.
async fn pusher_auth(
    app: &AppHandle,
    socket_id: &str,
    channel: &str,
) -> Result<String, SessionError> {
    let token = get_session_token(app).ok_or(SessionError::Auth)?;
    let body = json!({ "socketId": socket_id, "channelName": channel });
    let v: Value = tokio::time::timeout(HTTP_TIMEOUT, async {
        let resp = http_client()
            .post(format!("{}/pusher/auth", api_base_url()))
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(CONTENT_TYPE, "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| SessionError::Other(e.to_string()))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN
        {
            return Err(SessionError::Auth);
        }
        if !status.is_success() {
            return Err(SessionError::Other(format!(
                "/pusher/auth returned {}",
                status.as_u16()
            )));
        }
        resp.json::<Value>()
            .await
            .map_err(|e| SessionError::Other(e.to_string()))
    })
    .await
    .map_err(|_| SessionError::Other("/pusher/auth timed out".into()))??;
    v.get("auth")
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| SessionError::Other("missing auth in /pusher/auth response".into()))
}

struct InboxItem {
    source: String,
    source_id: Option<i64>,
    message: Option<String>,
    unread: bool,
}

/// GET /user-inbox-messages?limit=20 → parsed items (newest first).
async fn fetch_inbox(app: &AppHandle) -> Result<Vec<InboxItem>, SessionError> {
    let token = get_session_token(app).ok_or(SessionError::Auth)?;
    let v: Value = tokio::time::timeout(HTTP_TIMEOUT, async {
        let resp = http_client()
            .get(format!("{}/user-inbox-messages?limit=20", api_base_url()))
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(CONTENT_TYPE, "application/json")
            .send()
            .await
            .map_err(|e| SessionError::Other(e.to_string()))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN
        {
            return Err(SessionError::Auth);
        }
        if !status.is_success() {
            return Err(SessionError::Other(format!(
                "/user-inbox-messages returned {}",
                status.as_u16()
            )));
        }
        resp.json::<Value>()
            .await
            .map_err(|e| SessionError::Other(e.to_string()))
    })
    .await
    .map_err(|_| SessionError::Other("/user-inbox-messages timed out".into()))??;
    let items = v
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(items
        .iter()
        .map(|it| InboxItem {
            source: it.get("source").and_then(Value::as_str).unwrap_or("").to_string(),
            source_id: parse_id(it.get("source_id")),
            message: it.get("message").and_then(Value::as_str).map(String::from),
            unread: it.get("unread").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect())
}

/// source_id may arrive as a number or a numeric string.
fn parse_id(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }
}

/// Realtime handler: a live event is an explicit "this just happened" signal,
/// so notify unless oats already raised this prep itself (`notify_due_preps`).
/// Recording it in `seen` keeps the catch-up backstop from re-notifying the
/// same prep on the next (re)subscribe.
async fn handle_prep(
    app: &AppHandle,
    prep_id: i64,
    seen: &mut HashSet<i64>,
) -> Result<(), SessionError> {
    if !seen.insert(prep_id) {
        return Ok(());
    }
    let message = match fetch_inbox(app).await {
        Ok(items) => items
            .into_iter()
            .find(|m| m.source == MEETING_PREP_SOURCE && m.source_id == Some(prep_id))
            .and_then(|m| m.message),
        Err(SessionError::Auth) => return Err(SessionError::Auth),
        Err(SessionError::Other(e)) => {
            eprintln!("meeting-notifications: inbox fetch failed (using fallback body): {e}");
            None
        }
    };
    let (title, body) = build_notification(message.as_deref());
    show(app, &title, &body, prep_id);
    Ok(())
}

/// Catch-up backstop run on each (re)subscribe. On the first subscribe it only
/// seeds `seen` (no notifications); afterwards it surfaces unread meeting-preps
/// that arrived while we were disconnected/suspended.
async fn catch_up(
    app: &AppHandle,
    seen: &mut HashSet<i64>,
    seed_only: bool,
) -> Result<(), SessionError> {
    let items = match fetch_inbox(app).await {
        Ok(items) => items,
        Err(SessionError::Auth) => return Err(SessionError::Auth),
        Err(SessionError::Other(e)) => {
            eprintln!("meeting-notifications: catch-up inbox fetch failed: {e}");
            return Ok(());
        }
    };
    for item in items {
        if item.source != MEETING_PREP_SOURCE {
            continue;
        }
        let Some(id) = item.source_id else { continue };
        if seed_only {
            seen.insert(id);
        } else if item.unread && seen.insert(id) {
            let (title, body) = build_notification(item.message.as_deref());
            show(app, &title, &body, id);
        }
    }
    Ok(())
}

/// Oats's own prep notification: a meeting with a prep starts within
/// `PREP_LEAD_MS`. Ariso only sends a per-meeting event when the user picked
/// per-meeting delivery there (its "start of the day" digest sends none), so
/// this is what makes oats's toggle the one that decides. `seen` dedupes it
/// against the realtime path, whichever arrives first.
async fn notify_due_preps(app: &AppHandle, seen: &mut HashSet<i64>) -> Result<(), SessionError> {
    let meetings = match fetch_today_meetings(app).await {
        Ok(v) => v,
        Err(SessionError::Auth) => return Err(SessionError::Auth),
        Err(SessionError::Other(e)) => {
            eprintln!("meeting-notifications: meetings fetch failed: {e}");
            return Ok(());
        }
    };
    for due in due_preps_from(&meetings, chrono::Utc::now().timestamp_millis()) {
        if seen.insert(due.prep_id) {
            let body = due_prep_body(due.title.as_deref(), due.start.with_timezone(&chrono::Local));
            show(app, "Meeting prep ready", &body, due.prep_id);
        }
    }
    Ok(())
}

/// GET /meetings with no dates → today's meetings in the user's Ariso
/// timezone, each with its `prep_id` and participants.
async fn fetch_today_meetings(app: &AppHandle) -> Result<Value, SessionError> {
    let token = get_session_token(app).ok_or(SessionError::Auth)?;
    tokio::time::timeout(HTTP_TIMEOUT, async {
        let resp = http_client()
            .get(format!("{}/meetings", api_base_url()))
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(CONTENT_TYPE, "application/json")
            .send()
            .await
            .map_err(|e| SessionError::Other(e.to_string()))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN
        {
            return Err(SessionError::Auth);
        }
        if !status.is_success() {
            return Err(SessionError::Other(format!(
                "/meetings returned {}",
                status.as_u16()
            )));
        }
        resp.json::<Value>()
            .await
            .map_err(|e| SessionError::Other(e.to_string()))
    })
    .await
    .map_err(|_| SessionError::Other("/meetings timed out".into()))?
}

#[derive(Debug, PartialEq)]
struct DuePrep {
    prep_id: i64,
    title: Option<String>,
    start: chrono::DateTime<chrono::Utc>,
}

/// Pure selector (testable): meetings from a `/meetings` payload that have a
/// prep and start within `PREP_LEAD_MS` of `now_ms`, skipping cancelled ones
/// and ones the user declined.
fn due_preps_from(resp: &Value, now_ms: i64) -> Vec<DuePrep> {
    let Some(meetings) = resp.get("meetings").and_then(Value::as_array) else {
        return Vec::new();
    };
    meetings
        .iter()
        .filter(|m| !crate::tray_meeting::is_cancelled_status(m) && !declined_by_user(m))
        .filter_map(|m| {
            let prep_id = parse_id(m.get("prep_id"))?;
            let start = chrono::DateTime::parse_from_rfc3339(m.get("start_at")?.as_str()?)
                .ok()?
                .with_timezone(&chrono::Utc);
            let start_ms = start.timestamp_millis();
            let due = start_ms - PREP_LEAD_MS <= now_ms && now_ms < start_ms;
            due.then(|| DuePrep {
                prep_id,
                title: m
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(String::from),
                start,
            })
        })
        .collect()
}

/// Whether the signed-in user's own participant row says they declined.
fn declined_by_user(meeting: &Value) -> bool {
    meeting
        .get("participants")
        .and_then(Value::as_array)
        .is_some_and(|ps| {
            ps.iter().any(|p| {
                truthy(p.get("is_current_user"))
                    && p.get("attendance_status").and_then(Value::as_str) == Some("declined")
            })
        })
}

/// "Weekly sync starts at 2:30 PM." Generic over the timezone so tests can
/// pin one; production passes local time.
fn due_prep_body<Tz: chrono::TimeZone>(title: Option<&str>, start: chrono::DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let time = start.format("%-I:%M %p");
    match title {
        Some(t) => truncate(&format!("{t} starts at {time}."), 120),
        None => format!("Your meeting starts at {time}."),
    }
}

fn build_notification(message: Option<&str>) -> (String, String) {
    let title = "Meeting prep ready".to_string();
    let body = match message {
        Some(m) => truncate(&strip_markdown(m), 120),
        None => "Your meeting prep is ready.".to_string(),
    };
    (title, body)
}

/// The identifier a meeting-prep notification carries, so the click delegate
/// can recover the prep id. Not a registered URL scheme — nothing outside this
/// module ever resolves it; it only has to round-trip through UNC.
fn prep_link(prep_id: i64) -> String {
    format!("{PREP_LINK_SCHEME}{prep_id}")
}

/// Pure selector (testable): the prep id inside a notification identifier, or
/// None if the identifier isn't one of ours.
fn prep_id_from_link(identifier: &str) -> Option<i64> {
    identifier.strip_prefix(PREP_LINK_SCHEME)?.parse().ok()
}

/// The prep a notification click asked to open, waiting to be claimed by the
/// library window. Handed over through a slot (rather than the event payload)
/// because the click usually *creates* the library window — the frontend
/// listener isn't mounted yet, so an emitted payload would be dropped.
fn pending_prep_slot() -> &'static Mutex<Option<i64>> {
    static SLOT: OnceLock<Mutex<Option<i64>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// Claim the prep queued by a notification click (clearing it, so it opens
/// exactly once). Called by the library window on mount and on `PREP_OPEN_EVENT`.
#[tauri::command]
pub fn take_pending_meeting_prep() -> Option<i64> {
    pending_prep_slot().lock().unwrap().take()
}

/// Handle a meeting-prep notification click: queue the prep, then open (or
/// focus) the library window and nudge it. The window opens the meeting the
/// prep belongs to with its Prep tab active. Must run on the main thread —
/// `open_library_window` builds a webview.
fn open_prep_from_notification(app: &AppHandle, prep_id: i64) {
    use tauri::Emitter;
    *pending_prep_slot().lock().unwrap() = Some(prep_id);
    if let Err(e) = crate::commands::open_library_window(app) {
        eprintln!("meeting-notifications: failed to open library window: {e}");
    }
    // No-op when the window was just created (nothing is listening yet); that
    // case is covered by the mount-time claim.
    let _ = app.emit(PREP_OPEN_EVENT, ());
}

// ---------------------------------------------------------------------------
// Auto-record confirm/deny prompt
//
// When the mic monitor detects a meeting it asks here for a decision. The
// decision is surfaced by the custom borderless `meeting-prompt` window (Take
// notes / Dismiss with a countdown bar), which reports the user's choice back
// through the `resolve_meeting_prompt` command into the `oneshot` below. The
// user has 10 seconds to choose; if they don't, the caller's mode default
// applies (record when auto-record is on, skip when it's off). The default is
// also the window's primary button: Take notes when on, Dismiss when off. The
// UNUserNotificationCenter delegate in `macos_un` no longer carries the
// auto-record decision — it now handles only meeting-prep deep-link clicks and
// the silence-stop prompt's Keep / Stop buttons.
// ---------------------------------------------------------------------------

/// How long the prompt stays actionable before the caller's mode default wins.
const AUTO_RECORD_PROMPT_TIMEOUT: Duration = Duration::from_secs(10);

/// Grace window (seconds) shown by the silence prompt's countdown bar before the
/// recording auto-stops. Matches `SILENCE_GRACE_MS` in the frontend silence
/// watch; the bar is cosmetic — the frontend grace timer drives the actual stop.
const SILENCE_PROMPT_SECONDS: u64 = 60;

/// Inner size of the meeting-start notification window (logical px). Compact
/// single-row "native macOS mimic" layout from the design.
// The window is larger than the visible card: the view adds ~13px of transparent
// padding around the card so the corner dismiss button can straddle its corner.
const MEETING_PROMPT_W: f64 = 386.0;
const MEETING_PROMPT_H: f64 = 84.0;
/// Height while the "more options" menu (Dismiss) is expanded below the card.
const MEETING_PROMPT_H_EXPANDED: f64 = 102.0;

/// The route the meeting-start notification window loads. `seconds` drives the
/// countdown bar so it always matches `AUTO_RECORD_PROMPT_TIMEOUT`; `subtitle`,
/// when present, shows the live meeting's title (the view falls back to its own
/// default subtitle when it's absent). `default_record` is what the timeout
/// does: when false (auto-record off) `default=dismiss` makes the view lead with
/// Dismiss instead of Take notes. Values are URL-encoded so titles with
/// spaces/`&`/`#` survive the hash route.
fn meeting_prompt_url(seconds: u64, subtitle: Option<&str>, default_record: bool) -> String {
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    ser.append_pair("seconds", &seconds.to_string());
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        ser.append_pair("subtitle", s);
    }
    if !default_record {
        ser.append_pair("default", "dismiss");
    }
    format!("/#/meeting-prompt?{}", ser.finish())
}

/// Build (or focus) the borderless top-right notification window. Mirrors the
/// waveform pill: no decorations, transparent, always-on-top, never focused so
/// it can't interrupt the live meeting. Must run on the main thread.
fn open_meeting_prompt_window(
    app: &AppHandle,
    subtitle: Option<&str>,
    default_record: bool,
) -> Result<(), String> {
    let seconds = AUTO_RECORD_PROMPT_TIMEOUT.as_secs();
    open_meeting_prompt_window_at(app, meeting_prompt_url(seconds, subtitle, default_record))
}

/// Build the `meeting-prompt` window at `url` (the start prompt or the Ari
/// notice). Must run on the main thread.
fn open_meeting_prompt_window_at(app: &AppHandle, url: String) -> Result<(), String> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    // Only one prompt is live per meeting; replace any stale window.
    if let Some(existing) = app.get_webview_window("meeting-prompt") {
        let _ = existing.close();
    }
    let win = WebviewWindowBuilder::new(app, "meeting-prompt", WebviewUrl::App(url.into()))
    .title("")
    .inner_size(MEETING_PROMPT_W, MEETING_PROMPT_H)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .resizable(false)
    .shadow(false)
    .focused(false)
    .skip_taskbar(true)
    .build()
    .map_err(|e| e.to_string())?;

    // Dock to the top-right of the primary monitor with a margin — the macOS
    // notification corner.
    if let Ok(Some(monitor)) = win.primary_monitor() {
        let scale = monitor.scale_factor();
        let msize = monitor.size();
        let mpos = monitor.position();
        let win_w = (MEETING_PROMPT_W * scale).round() as i32;
        let margin = (16.0 * scale).round() as i32;
        let x = mpos.x + msize.width as i32 - win_w - margin;
        let y = mpos.y + margin;
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    }
    Ok(())
}

/// Tracks which opener currently owns the shared `meeting-prompt` window. The
/// start prompt and the Ari notice both use that one label, so a stale timer
/// closing "the window" could otherwise tear down a newer prompt that replaced
/// it. Each opener `claim`s a token and may close only while it still `owns` it.
#[derive(Default)]
struct PromptOwner(AtomicU64);

impl PromptOwner {
    fn claim(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn owns(&self, token: u64) -> bool {
        self.0.load(Ordering::SeqCst) == token
    }
}

fn prompt_owner() -> &'static PromptOwner {
    static OWNER: OnceLock<PromptOwner> = OnceLock::new();
    OWNER.get_or_init(PromptOwner::default)
}

/// Close the notification window if it is still up and still belongs to the
/// opener holding `token` (after a decision or timeout). Must run on the main
/// thread.
fn close_meeting_prompt_window(app: &AppHandle, token: u64) {
    if !prompt_owner().owns(token) {
        return;
    }
    if let Some(win) = app.get_webview_window("meeting-prompt") {
        let _ = win.close();
    }
}

/// Command the notification view calls when the user picks an action. Rust owns
/// the clock, so this only delivers the decision; `prompt_auto_record` closes
/// the window once it receives it (or on timeout).
#[tauri::command]
pub async fn resolve_meeting_prompt(_app: AppHandle, record: bool) -> Result<(), String> {
    deliver_auto_record_decision(record);
    Ok(())
}

/// Grow/shrink the notification window so the view can reveal a small "more
/// options" menu (Dismiss) below the card. Window sizing must happen on the main
/// thread; the top-left stays pinned so the window grows downward.
#[tauri::command]
pub async fn resize_meeting_prompt(app: AppHandle, expanded: bool) -> Result<(), String> {
    let height = if expanded {
        MEETING_PROMPT_H_EXPANDED
    } else {
        MEETING_PROMPT_H
    };
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app_main.get_webview_window("meeting-prompt") {
            let _ = win.set_size(tauri::LogicalSize::new(MEETING_PROMPT_W, height));
        }
    });
    Ok(())
}

/// One-shot sender for the in-flight auto-record prompt. The notification
/// delegate (ObjC callback, main thread) fills it when a button is tapped; the
/// awaiting `prompt_auto_record` task receives the choice. Only one prompt is
/// ever live at a time — the mic monitor stays in its Recording phase until the
/// meeting ends — so a new prompt simply replaces any stale sender.
fn prompt_slot() -> &'static Mutex<Option<oneshot::Sender<bool>>> {
    static SLOT: OnceLock<Mutex<Option<oneshot::Sender<bool>>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// Deliver the user's choice from the notification delegate to the awaiting
/// `prompt_auto_record`. No-op if nothing is waiting (already timed out).
fn deliver_auto_record_decision(record: bool) {
    if let Some(tx) = prompt_slot().lock().unwrap().take() {
        let _ = tx.send(record);
    }
}

/// Resolve any in-flight auto-record prompt as "don't record". Used when the
/// Ari notice takes over the window: dropping the sender would make the
/// prompt fall back to `default_record`, which could start recording while
/// the notice says oats won't.
fn cancel_pending_auto_record() {
    deliver_auto_record_decision(false);
}

/// How the auto-record prompt ended. The caller needs to tell a click from the
/// timeout default: only the default may be discarded when the call it was for
/// has since ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PromptOutcome {
    /// Explicitly resolved: the user clicked, or the Ari notice cancelled it.
    Chosen(bool),
    /// Nobody answered (timed out or replaced), so the mode default applies.
    Default(bool),
}

/// What to do when the mic monitor detects a call starting.
#[derive(Debug, PartialEq)]
pub enum StartDecision {
    /// Show the Record/Dismiss countdown; `subtitle` is the live meeting's title.
    Prompt { subtitle: Option<String> },
    /// Ari (the notetaker bot) is joining or already in the call: skip the
    /// countdown, don't record, and show an informational notice instead.
    AriPresent { joining: bool, title: Option<String> },
    /// The meeting is flagged for server-side auto-join but Ari isn't in yet; an
    /// Ariso notetaker will record it, so skip silently (no prompt, no record).
    SkipAutoJoin,
}

/// Decide whether a newly detected call gets the record countdown. Only the
/// Ariso backend has a calendar; everything else — and any network/parse error
/// — falls back to a plain prompt so detection proceeds normally.
pub async fn start_decision(app: &AppHandle) -> StartDecision {
    match fetch_meetings_around_now(app).await {
        Some(v) => start_decision_from(&v, chrono::Utc::now().timestamp_millis()),
        None => StartDecision::Prompt { subtitle: None },
    }
}

/// Pure (testable): the start decision for the `/meetings` response at `now_ms`.
/// Ari presence (status `joining`/`joined`) wins over the auto-join flag, since
/// it reflects what's actually happening rather than what was scheduled.
fn start_decision_from(resp: &Value, now_ms: i64) -> StartDecision {
    let title = current_meeting_title_from(resp, now_ms);
    if let Some(joining) = current_meeting_ari_presence_from(resp, now_ms) {
        return StartDecision::AriPresent { joining, title };
    }
    if current_meeting_auto_join_from(resp, now_ms) {
        return StartDecision::SkipAutoJoin;
    }
    StartDecision::Prompt { subtitle: title }
}

/// GET `/meetings` for now ±2h (Ariso backend only). None on any error. Covers
/// all the user's workspaces on purpose: Ari joining a call from another one
/// still means oats shouldn't record it too.
async fn fetch_meetings_around_now(app: &AppHandle) -> Option<Value> {
    use crate::commands::{active_backend, api_base_url, get_session_token, http_client};
    if active_backend(app) != "ariso" {
        return None;
    }
    let token = get_session_token(app)?;
    let now = chrono::Utc::now();
    let start = (now - chrono::Duration::hours(2)).to_rfc3339();
    let end = (now + chrono::Duration::hours(2)).to_rfc3339();
    tokio::time::timeout(HTTP_TIMEOUT, async {
        http_client()
            .get(format!("{}/meetings", api_base_url()))
            .query(&[("startDate", start.as_str()), ("endDate", end.as_str())])
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(CONTENT_TYPE, "application/json")
            .send()
            .await
            .ok()?
            .json::<Value>()
            .await
            .ok()
    })
    .await
    .ok()
    .flatten()
}

/// Pure selector (testable): the *current* meeting in a `/meetings` response.
/// "Current" mirrors the frontend's `pickDefaultMeeting`: a meeting is current
/// when `start - 5min <= now <= start + 60min`; if several overlap, the latest
/// start wins (the one you most recently joined).
fn current_meeting_from(resp: &Value, now_ms: i64) -> Option<&Value> {
    const FIVE_MIN_MS: i64 = 5 * 60_000;
    const SIXTY_MIN_MS: i64 = 60 * 60_000;
    let meetings = resp.get("meetings").and_then(Value::as_array)?;
    let mut current: Option<(i64, &Value)> = None;
    for m in meetings {
        let Some(start_str) = m.get("start_at").and_then(Value::as_str) else {
            continue;
        };
        let Ok(start_ms) = chrono::DateTime::parse_from_rfc3339(start_str)
            .map(|dt| dt.timestamp_millis())
        else {
            continue;
        };
        let is_current = start_ms - FIVE_MIN_MS <= now_ms && now_ms <= start_ms + SIXTY_MIN_MS;
        if is_current && current.is_none_or(|(s, _)| start_ms >= s) {
            current = Some((start_ms, m));
        }
    }
    current.map(|(_, m)| m)
}

/// Pure selector (testable): whether the current meeting is auto-join-scheduled.
fn current_meeting_auto_join_from(resp: &Value, now_ms: i64) -> bool {
    current_meeting_from(resp, now_ms).is_some_and(|m| truthy(m.get("auto_join_scheduled")))
}

/// Pure selector (testable): title of the current meeting. None when there is
/// no current meeting or its title is null/empty.
fn current_meeting_title_from(resp: &Value, now_ms: i64) -> Option<String> {
    current_meeting_from(resp, now_ms)?
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Pure selector (testable): `Some(joining)` when Ari is in the current meeting
/// — `Some(true)` for status `joining`, `Some(false)` for `joined` — else None.
/// Case/whitespace-tolerant like the frontend's `statusIs`.
fn current_meeting_ari_presence_from(resp: &Value, now_ms: i64) -> Option<bool> {
    let status = current_meeting_from(resp, now_ms)?.get("status")?.as_str()?;
    match status.trim().to_ascii_lowercase().as_str() {
        "joining" => Some(true),
        "joined" => Some(false),
        _ => None,
    }
}

/// Lenient truthiness for an API flag that may arrive as a bool, 0/1, or string.
fn truthy(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().map(|i| i != 0).unwrap_or(false),
        Some(Value::String(s)) => s == "true" || s == "1",
        _ => false,
    }
}

/// Show the auto-record confirm/deny notification and await the user's choice.
/// Resolves to the user's choice, or to `default_record` if they don't respond
/// within the 10s window.
/// `subtitle` is the live meeting's title, if known (see `start_decision`).
pub async fn prompt_auto_record(
    app: &AppHandle,
    subtitle: Option<String>,
    default_record: bool,
) -> PromptOutcome {
    let (tx, rx) = oneshot::channel();
    *prompt_slot().lock().unwrap() = Some(tx);
    let token = show_auto_record_prompt(app, subtitle, default_record);
    let outcome = match tokio::time::timeout(AUTO_RECORD_PROMPT_TIMEOUT, rx).await {
        Ok(Ok(record)) => PromptOutcome::Chosen(record),
        // Timed out, or the sender was dropped/replaced — apply the mode
        // default and drop any stale sender we still own.
        _ => {
            let _ = prompt_slot().lock().unwrap().take();
            PromptOutcome::Default(default_record)
        }
    };
    // Tear the window down on the main thread (decision made or timed out),
    // unless a newer prompt/notice has since taken it over.
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || close_meeting_prompt_window(&app_main, token));
    outcome
}

/// How long the "Ari is in this meeting" notice stays up before closing itself.
const ARI_NOTICE_DURATION: Duration = Duration::from_secs(6);

/// Route for the informational "Ari is joining / has joined" notice. Same
/// window and view as the start prompt, in `mode=ari`: no actions, just a
/// dismiss button and a cosmetic countdown matching `ARI_NOTICE_DURATION`.
fn ari_notice_url(seconds: u64, joining: bool, subtitle: Option<&str>) -> String {
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    ser.append_pair("seconds", &seconds.to_string());
    ser.append_pair("mode", "ari");
    ser.append_pair("ari", if joining { "joining" } else { "joined" });
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        ser.append_pair("subtitle", s);
    }
    format!("/#/meeting-prompt?{}", ser.finish())
}

/// Ari is in the call, so oats won't prompt or record: tell the user why with a
/// short self-dismissing notice instead of the countdown.
pub async fn show_ari_notice(app: &AppHandle, joining: bool, title: Option<String>) {
    let url = ari_notice_url(ARI_NOTICE_DURATION.as_secs(), joining, title.as_deref());
    cancel_pending_auto_record();
    let token = prompt_owner().claim();
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        // A newer opener claimed the window before this ran: don't replace it.
        if !prompt_owner().owns(token) {
            return;
        }
        if let Err(e) = open_meeting_prompt_window_at(&app_main, url) {
            eprintln!("meeting-prompt: failed to open Ari notice window: {e}");
        }
    });
    tokio::time::sleep(ARI_NOTICE_DURATION).await;
    // Close only our own notice: a Record/Dismiss prompt that replaced it
    // mid-countdown must stay up so its decision remains visible.
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || close_meeting_prompt_window(&app_main, token));
}

/// Open the meeting-start notification window. Window creation must happen on
/// the main thread (like `open_waveform_window`), so dispatch there. Returns
/// the ownership token for `close_meeting_prompt_window`.
fn show_auto_record_prompt(
    app: &AppHandle,
    subtitle: Option<String>,
    default_record: bool,
) -> u64 {
    let token = prompt_owner().claim();
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        // A newer opener claimed the window before this ran: don't replace it.
        if !prompt_owner().owns(token) {
            return;
        }
        if let Err(e) = open_meeting_prompt_window(&app_main, subtitle.as_deref(), default_record)
        {
            eprintln!("meeting-prompt: failed to open notification window: {e}");
        }
    });
    token
}

/// Initialize native notification support. On a macOS bundle this installs the
/// UNUserNotificationCenter delegate (which handles clicks) — MUST be called on
/// the main thread. In dev / on other platforms it's a no-op (the plugin path
/// is used instead).
#[allow(unused_variables)]
pub fn init_native(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    if !tauri::is_dev() {
        macos_un::init(app);
    }
}

/// Show the notification. On a macOS bundle we use UNUserNotificationCenter
/// directly (the plugin exposes no click handling on desktop) so the delegate
/// can open the prep in-app on click; the prep link rides along as the request
/// id. In dev and on other platforms we fall back to the plugin (no click).
fn show(app: &AppHandle, title: &str, body: &str, prep_id: i64) {
    remember_shown(app, prep_id);
    #[cfg(target_os = "macos")]
    if !tauri::is_dev() {
        macos_un::show(app, title, body, &prep_link(prep_id));
        return;
    }
    let _ = prep_id; // click-to-open is only wired up for the macOS bundle
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("meeting-notifications: failed to show notification: {e}");
    }
}

/// Preps oats has already shown, kept on disk as `{ "<prep id>": shown_at_ms }`.
/// A start-of-day Ariso user has no inbox rows for the catch-up to seed `seen`
/// from, so without this, turning the toggle off and on, signing in again, or
/// relaunching would repeat every prep still inside its lead window.
const SHOWN_PATH: &str = "shown-meeting-preps.json";
const SHOWN_KEY: &str = "shown";

/// Well past any lead window; keeps the file to about a day of preps.
const SHOWN_TTL_MS: i64 = 24 * 60 * 60_000;

fn load_shown(app: &AppHandle) -> HashSet<i64> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    match app.store(SHOWN_PATH) {
        Ok(store) => shown_ids_from(store.get(SHOWN_KEY).as_ref(), now_ms),
        Err(_) => HashSet::new(),
    }
}

fn remember_shown(app: &AppHandle, prep_id: i64) {
    let Ok(store) = app.store(SHOWN_PATH) else {
        return;
    };
    let now_ms = chrono::Utc::now().timestamp_millis();
    store.set(SHOWN_KEY, with_shown(store.get(SHOWN_KEY).as_ref(), prep_id, now_ms));
    if let Err(e) = store.save() {
        eprintln!("meeting-notifications: failed to save shown preps: {e}");
    }
}

/// Pure (testable): the prep ids in the stored map shown within the last day.
fn shown_ids_from(stored: Option<&Value>, now_ms: i64) -> HashSet<i64> {
    recent_shown(stored, now_ms)
        .keys()
        .filter_map(|id| id.parse().ok())
        .collect()
}

/// Pure (testable): the stored map with entries older than a day dropped and
/// `prep_id` recorded as shown at `now_ms`.
fn with_shown(stored: Option<&Value>, prep_id: i64, now_ms: i64) -> Value {
    let mut shown = recent_shown(stored, now_ms);
    shown.insert(prep_id.to_string(), json!(now_ms));
    Value::Object(shown)
}

fn recent_shown(stored: Option<&Value>, now_ms: i64) -> serde_json::Map<String, Value> {
    stored
        .and_then(Value::as_object)
        .map(|shown| {
            shown
                .iter()
                .filter(|(_, at)| at.as_i64().is_some_and(|at| now_ms - at < SHOWN_TTL_MS))
                .map(|(id, at)| (id.clone(), at.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// UNUserNotificationCenter integration: a delegate receives the click on the
/// main thread (non-blocking) and opens the prep the request identifier points
/// at. UNC requires a properly signed (Developer ID) app; in unsigned builds
/// `addNotificationRequest` errors and we fall back to the plugin.
#[cfg(target_os = "macos")]
mod macos_un {
    use std::sync::OnceLock;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, AnyThread};
    use objc2_foundation::{NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
        UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
        UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };
    use tauri::AppHandle;
    use tauri_plugin_notification::NotificationExt;

    define_class!(
        // SAFETY: superclass NSObject has no subclassing requirements and we
        // don't implement Drop.
        #[unsafe(super(NSObject))]
        #[name = "ArisoNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            // Show notifications even when the app is frontmost.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                completion: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                let opts = UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List
                    | UNNotificationPresentationOptions::Sound;
                completion.call((opts,));
            }

            // Open the prep the request identifier points at, in-app. This
            // callback already runs on the main thread, which is what window
            // creation in `open_prep_from_notification` requires.
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                completion: &block2::DynBlock<dyn Fn()>,
            ) {
                let identifier = response.notification().request().identifier().to_string();
                if let (Some(prep_id), Some(app)) =
                    (super::prep_id_from_link(&identifier), app_handle())
                {
                    super::open_prep_from_notification(app, prep_id);
                }
                completion.call(());
            }
        }
    );

    impl Delegate {
        fn new() -> Retained<Self> {
            unsafe { msg_send![Self::alloc(), init] }
        }
    }

    fn err_desc(err: *mut NSError) -> Option<String> {
        if err.is_null() {
            None
        } else {
            Some(unsafe { &*err }.localizedDescription().to_string())
        }
    }

    /// The handle the click callback routes through. Stored once at init: the
    /// ObjC delegate is a plain class with no Rust state of its own.
    static APP: OnceLock<AppHandle> = OnceLock::new();

    fn app_handle() -> Option<&'static AppHandle> {
        APP.get()
    }

    /// Install the delegate (retained for the process lifetime — it's a weak
    /// property) and request authorization. Must run on the main thread.
    pub fn init(app: &AppHandle) {
        let _ = APP.set(app.clone());
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let delegate = Delegate::new();
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // setDelegate stores a weak reference; leak a strong ref so the
        // delegate lives for the whole process.
        std::mem::forget(delegate);
        let handler = RcBlock::new(|_granted: Bool, _err: *mut NSError| {});
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &handler,
        );
    }

    pub fn show(app: &AppHandle, title: &str, body: &str, url: &str) {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let identifier = NSString::from_str(url);
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &identifier,
            &content,
            None,
        );
        let app = app.clone();
        let title = title.to_string();
        let body = body.to_string();
        let handler = RcBlock::new(move |err: *mut NSError| {
            if let Some(desc) = err_desc(err) {
                // UNUserNotificationCenter rejects unsigned/ad-hoc builds
                // (UNErrorDomain 1). Fall back to the plugin so the notification
                // still displays — click-to-open is unavailable on that path but
                // works in a properly Developer-ID-signed build.
                eprintln!("meeting-notifications: UNC unavailable ({desc}); using plugin fallback");
                let _ = app
                    .notification()
                    .builder()
                    .title(&title)
                    .body(&body)
                    .show();
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&handler));
    }
}

/// Strip common markdown to plain text and collapse whitespace (mirrors the
/// former JS `stripMarkdown`).
fn strip_markdown(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut prev_space = false;
    for ch in md.chars() {
        let c = if matches!(ch, '#' | '>' | '*' | '_' | '`' | '~' | '[' | ']') {
            continue;
        } else if ch.is_whitespace() {
            ' '
        } else {
            ch
        };
        if c == ' ' {
            if prev_space {
                continue;
            }
            prev_space = true;
        } else {
            prev_space = false;
        }
        out.push(c);
    }
    out.trim().to_string()
}

fn truncate(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let mut s: String = chars[..max.saturating_sub(1)].iter().collect();
    s = s.trim_end().to_string();
    s.push('…');
    s
}

#[tauri::command]
pub async fn sync_meeting_notifications(app: AppHandle) -> Result<(), String> {
    sync(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn stop_meeting_notifications(app: AppHandle) -> Result<(), String> {
    stop(&app);
    Ok(())
}

/// Route + params for the silence-stop prompt window. `seconds` drives the
/// countdown bar; `subtitle`, when present, is the live meeting's title (the
/// view hides the subtitle line when it's absent). URL-encoded so titles with
/// spaces/`&`/`#` survive the hash route.
fn silence_prompt_url(seconds: u64, subtitle: Option<&str>) -> String {
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    ser.append_pair("seconds", &seconds.to_string());
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        ser.append_pair("subtitle", s);
    }
    format!("/#/silence-prompt?{}", ser.finish())
}

/// Build (or replace) the borderless top-right silence prompt window. A sibling
/// of the meeting-start prompt — same chrome (no decorations, transparent,
/// always-on-top, never focused). Must run on the main thread.
fn open_silence_prompt_window(app: &AppHandle, subtitle: Option<&str>) -> Result<(), String> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    // Only one silence prompt is live per recording; replace any stale window.
    if let Some(existing) = app.get_webview_window("silence-prompt") {
        let _ = existing.close();
    }
    let win = WebviewWindowBuilder::new(
        app,
        "silence-prompt",
        WebviewUrl::App(silence_prompt_url(SILENCE_PROMPT_SECONDS, subtitle).into()),
    )
    .title("")
    .inner_size(MEETING_PROMPT_W, MEETING_PROMPT_H)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .resizable(false)
    .shadow(false)
    .focused(false)
    .skip_taskbar(true)
    .build()
    .map_err(|e| e.to_string())?;

    // Dock to the top-right of the primary monitor — the macOS notification corner.
    if let Ok(Some(monitor)) = win.primary_monitor() {
        let scale = monitor.scale_factor();
        let msize = monitor.size();
        let mpos = monitor.position();
        let win_w = (MEETING_PROMPT_W * scale).round() as i32;
        let margin = (16.0 * scale).round() as i32;
        let x = mpos.x + msize.width as i32 - win_w - margin;
        let y = mpos.y + margin;
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    }
    Ok(())
}

/// Close the silence prompt window if it is still up.
fn close_silence_prompt_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("silence-prompt") {
        let _ = win.close();
    }
}

/// Show the silence-stop prompt as a borderless window (replaces the old native
/// notification). `subtitle`, when present, is the live meeting's title. Window
/// creation must happen on the main thread, so dispatch there.
#[tauri::command]
pub fn show_silence_prompt(app: AppHandle, subtitle: Option<String>) {
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Err(e) = open_silence_prompt_window(&app_main, subtitle.as_deref()) {
            eprintln!("silence-prompt: failed to open prompt window: {e}");
        }
    });
}

/// Close the silence prompt window (audio resumed, paused, or recording ended).
#[tauri::command]
pub fn dismiss_silence_prompt(app: AppHandle) {
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || close_silence_prompt_window(&app_main));
}

/// The silence prompt view's choice: `stop` stops the recording, otherwise keep
/// recording. Emits the event the recorder window listens for (its silence state
/// machine acts on it), then closes the prompt window.
#[tauri::command]
pub fn resolve_silence_prompt(app: AppHandle, stop: bool) {
    use tauri::Emitter;
    let event = if stop {
        "silence-prompt://stop"
    } else {
        "silence-prompt://keep"
    };
    let _ = app.emit(event, ());
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || close_silence_prompt_window(&app_main));
}

/// Grow/shrink the silence prompt window so the view can reveal the Dismiss menu
/// below the card. Sizing must happen on the main thread; the top-left stays
/// pinned so the window grows downward.
#[tauri::command]
pub async fn resize_silence_prompt(app: AppHandle, expanded: bool) -> Result<(), String> {
    let height = if expanded {
        MEETING_PROMPT_H_EXPANDED
    } else {
        MEETING_PROMPT_H
    };
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app_main.get_webview_window("silence-prompt") {
            let _ = win.set_size(tauri::LogicalSize::new(MEETING_PROMPT_W, height));
        }
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// Meeting-switch prompt
//
// Sibling of the silence prompt. When the NEXT calendar meeting starts while a
// recording attached to the previous one is still running, the frontend watch
// shows this "Meeting started" card offering Take notes (finalize the current
// recording in the background and immediately record the new meeting) / Keep
// recording. Same borderless top-right chrome; the click is forwarded as
// `meeting-switch-prompt://switch` | `://keep`. Ignoring it keeps recording.
// ---------------------------------------------------------------------------

/// Cosmetic countdown (seconds) on the card. MUST equal the frontend
/// MEETING_SWITCH_PROMPT_TIMEOUT_MS (30_000) that actually dismisses the card.
const MEETING_SWITCH_PROMPT_SECONDS: u64 = 30;

/// Route + params for the meeting-switch prompt window. This loads the SAME
/// card view as the meeting-start prompt — `mode=switch` swaps its resolve
/// commands and the secondary button label. `seconds` drives the cosmetic
/// countdown bar; `subtitle`, when present, is the NEXT meeting's title.
fn meeting_switch_prompt_url(seconds: u64, subtitle: Option<&str>) -> String {
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    ser.append_pair("seconds", &seconds.to_string());
    ser.append_pair("mode", "switch");
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        ser.append_pair("subtitle", s);
    }
    format!("/#/meeting-prompt?{}", ser.finish())
}

/// Build (or replace) the borderless top-right meeting-switch prompt window.
/// Same chrome as the silence prompt. Must run on the main thread.
fn open_meeting_switch_prompt_window(app: &AppHandle, subtitle: Option<&str>) -> Result<(), String> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    if let Some(existing) = app.get_webview_window("meeting-switch-prompt") {
        let _ = existing.close();
    }
    let win = WebviewWindowBuilder::new(
        app,
        "meeting-switch-prompt",
        WebviewUrl::App(meeting_switch_prompt_url(MEETING_SWITCH_PROMPT_SECONDS, subtitle).into()),
    )
    .title("")
    .inner_size(MEETING_PROMPT_W, MEETING_PROMPT_H)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .resizable(false)
    .shadow(false)
    .focused(false)
    .skip_taskbar(true)
    .build()
    .map_err(|e| e.to_string())?;

    if let Ok(Some(monitor)) = win.primary_monitor() {
        let scale = monitor.scale_factor();
        let msize = monitor.size();
        let mpos = monitor.position();
        let win_w = (MEETING_PROMPT_W * scale).round() as i32;
        let margin = (16.0 * scale).round() as i32;
        let x = mpos.x + msize.width as i32 - win_w - margin;
        let y = mpos.y + margin;
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    }
    Ok(())
}

/// Close the meeting-switch prompt window if it is still up.
fn close_meeting_switch_prompt_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("meeting-switch-prompt") {
        let _ = win.close();
    }
}

/// Show the meeting-switch prompt. `subtitle`, when present, is the next
/// meeting's title. Window creation must happen on the main thread.
#[tauri::command]
pub fn show_meeting_switch_prompt(app: AppHandle, subtitle: Option<String>) {
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Err(e) = open_meeting_switch_prompt_window(&app_main, subtitle.as_deref()) {
            eprintln!("meeting-switch-prompt: failed to open prompt window: {e}");
        }
    });
}

/// Close the meeting-switch prompt window (kept, ignored/timed-out, or the
/// recording ended).
#[tauri::command]
pub fn dismiss_meeting_switch_prompt(app: AppHandle) {
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || close_meeting_switch_prompt_window(&app_main));
}

/// The view's choice: `switch` finalizes the current recording and starts the
/// next meeting's, otherwise keep. Emits the event the recorder window listens
/// for, then closes the prompt window.
#[tauri::command]
pub fn resolve_meeting_switch_prompt(app: AppHandle, switch: bool) {
    use tauri::Emitter;
    let event = if switch {
        "meeting-switch-prompt://switch"
    } else {
        "meeting-switch-prompt://keep"
    };
    let _ = app.emit(event, ());
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || close_meeting_switch_prompt_window(&app_main));
}

/// Grow/shrink the window so the view can reveal the "Keep recording" menu below
/// the card. Sizing must happen on the main thread; the top-left stays pinned.
#[tauri::command]
pub async fn resize_meeting_switch_prompt(app: AppHandle, expanded: bool) -> Result<(), String> {
    let height = if expanded {
        MEETING_PROMPT_H_EXPANDED
    } else {
        MEETING_PROMPT_H
    };
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app_main.get_webview_window("meeting-switch-prompt") {
            let _ = win.set_size(tauri::LogicalSize::new(MEETING_PROMPT_W, height));
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_later_prompt_takes_ownership_of_the_shared_window() {
        let owner = PromptOwner::default();
        let notice = owner.claim();
        assert!(owner.owns(notice));
        // A Record/Dismiss prompt replaces the Ari notice mid-countdown: the
        // notice's timer must no longer be allowed to close the window.
        let prompt = owner.claim();
        assert!(!owner.owns(notice));
        assert!(owner.owns(prompt));
    }

    #[test]
    fn an_ari_notice_resolves_a_pending_prompt_as_do_not_record() {
        // A Record/Dismiss countdown can outlive a mic-monitor restart. When the
        // Ari notice takes the window, that countdown must resolve "don't
        // record" instead of timing out to `default_record`.
        let (tx, mut rx) = oneshot::channel();
        *prompt_slot().lock().unwrap() = Some(tx);
        cancel_pending_auto_record();
        assert_eq!(rx.try_recv(), Ok(false));
        assert!(prompt_slot().lock().unwrap().is_none());
    }

    #[test]
    fn inbox_event_yields_the_meeting_prep_id() {
        let data = json!({ "source": "meeting_prep", "sourceId": 5145 });
        assert_eq!(meeting_prep_id_from_event(&data), Some(5145));
    }

    #[test]
    fn inbox_event_accepts_a_numeric_string_source_id() {
        let data = json!({ "source": "meeting_prep", "sourceId": "5145" });
        assert_eq!(meeting_prep_id_from_event(&data), Some(5145));
    }

    #[test]
    fn inbox_event_ignores_other_sources() {
        let data = json!({ "source": "slack_summary", "sourceId": 7 });
        assert_eq!(meeting_prep_id_from_event(&data), None);
    }

    #[test]
    fn inbox_event_without_a_usable_source_id_is_ignored() {
        assert_eq!(
            meeting_prep_id_from_event(&json!({ "source": "meeting_prep" })),
            None
        );
        assert_eq!(
            meeting_prep_id_from_event(&json!({ "source": "meeting_prep", "sourceId": null })),
            None
        );
        assert_eq!(meeting_prep_id_from_event(&json!({ "sourceId": 5145 })), None);
    }

    #[test]
    fn inbox_event_survives_pushers_json_encoded_data() {
        // Pusher delivers `data` as a JSON-encoded string; `inner_json` decodes
        // it before the selector sees it.
        let frame = json!({
            "event": "inbox-message-ready",
            "data": r#"{"source":"meeting_prep","sourceId":5145}"#
        });
        assert_eq!(meeting_prep_id_from_event(&inner_json(&frame)), Some(5145));
    }

    #[test]
    fn prep_link_round_trips_the_prep_id() {
        assert_eq!(prep_link(5145), "oats-prep://5145");
        assert_eq!(prep_id_from_link(&prep_link(5145)), Some(5145));
    }

    #[test]
    fn prep_id_from_link_rejects_foreign_identifiers() {
        assert_eq!(prep_id_from_link("https://web.ari.ariso.ai/x"), None);
        assert_eq!(prep_id_from_link("oats-prep://not-a-number"), None);
        assert_eq!(prep_id_from_link(""), None);
    }

    #[test]
    fn meeting_prompt_url_carries_the_timeout_seconds() {
        assert_eq!(super::meeting_prompt_url(10, None, true), "/#/meeting-prompt?seconds=10");
        assert_eq!(super::meeting_prompt_url(7, None, true), "/#/meeting-prompt?seconds=7");
    }

    #[test]
    fn meeting_prompt_url_encodes_the_subtitle() {
        assert_eq!(
            super::meeting_prompt_url(10, Some("Standup"), true),
            "/#/meeting-prompt?seconds=10&subtitle=Standup"
        );
        // Spaces and reserved chars must survive the hash route.
        assert_eq!(
            super::meeting_prompt_url(10, Some("Q3 Plan & Review"), true),
            "/#/meeting-prompt?seconds=10&subtitle=Q3+Plan+%26+Review"
        );
        // Empty subtitle is omitted entirely.
        assert_eq!(super::meeting_prompt_url(10, Some(""), true), "/#/meeting-prompt?seconds=10");
    }

    #[test]
    fn meeting_prompt_url_marks_dismiss_as_the_default_when_auto_record_is_off() {
        // Auto-record off: the countdown ends in a no-op, so the view leads with
        // Dismiss. On (the default) adds nothing, keeping Take notes primary.
        assert_eq!(
            super::meeting_prompt_url(10, None, false),
            "/#/meeting-prompt?seconds=10&default=dismiss"
        );
        assert_eq!(
            super::meeting_prompt_url(10, Some("Standup"), false),
            "/#/meeting-prompt?seconds=10&subtitle=Standup&default=dismiss"
        );
    }

    #[test]
    fn silence_prompt_url_carries_the_grace_seconds() {
        assert_eq!(super::silence_prompt_url(60, None), "/#/silence-prompt?seconds=60");
    }

    #[test]
    fn silence_prompt_url_encodes_the_subtitle_and_omits_when_empty() {
        assert_eq!(
            super::silence_prompt_url(60, Some("Q3 Plan & Review")),
            "/#/silence-prompt?seconds=60&subtitle=Q3+Plan+%26+Review"
        );
        // No meeting title → the subtitle is omitted (the view hides the line).
        assert_eq!(super::silence_prompt_url(60, Some("")), "/#/silence-prompt?seconds=60");
        assert_eq!(super::silence_prompt_url(60, None), "/#/silence-prompt?seconds=60");
    }

    #[test]
    fn current_meeting_title_picks_the_active_meeting() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-10), "title": "Standup" }
        ]});
        assert_eq!(
            current_meeting_title_from(&resp, NOW_MS),
            Some("Standup".to_string())
        );
    }

    #[test]
    fn current_meeting_title_is_none_when_null_or_empty() {
        let null = json!({ "meetings": [ { "id": 1, "start_at": at(-10), "title": null } ]});
        assert_eq!(current_meeting_title_from(&null, NOW_MS), None);
        let empty = json!({ "meetings": [ { "id": 1, "start_at": at(-10), "title": "" } ]});
        assert_eq!(current_meeting_title_from(&empty, NOW_MS), None);
    }

    #[test]
    fn current_meeting_title_ignores_non_current_meetings() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-120), "title": "Old" }
        ]});
        assert_eq!(current_meeting_title_from(&resp, NOW_MS), None);
    }

    #[test]
    fn latest_starting_current_meeting_title_wins_on_overlap() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-50), "title": "Earlier" },
            { "id": 2, "start_at": at(-2),  "title": "Active" }
        ]});
        assert_eq!(
            current_meeting_title_from(&resp, NOW_MS),
            Some("Active".to_string())
        );
    }

    // 2026-06-16T12:00:00Z in epoch-ms, used as "now" across the cases.
    const NOW_MS: i64 = 1_781_956_800_000;

    fn at(offset_min: i64) -> String {
        let dt = chrono::DateTime::from_timestamp_millis(NOW_MS + offset_min * 60_000).unwrap();
        dt.to_rfc3339()
    }

    fn due_ids(resp: &Value) -> Vec<i64> {
        due_preps_from(resp, NOW_MS).into_iter().map(|d| d.prep_id).collect()
    }

    #[test]
    fn due_preps_are_meetings_with_a_prep_starting_within_the_lead() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(8), "title": "Weekly sync", "prep_id": 41 },
            { "id": 2, "start_at": at(10), "title": "Edge", "prep_id": "42" },
            { "id": 3, "start_at": at(5), "title": "No prep", "prep_id": null },
            { "id": 4, "start_at": at(11), "title": "Too early", "prep_id": 44 },
            { "id": 5, "start_at": at(0), "title": "Starting now", "prep_id": 45 },
            { "id": 6, "start_at": at(-5), "title": "Started", "prep_id": 46 }
        ]});
        assert_eq!(
            due_preps_from(&resp, NOW_MS),
            vec![
                DuePrep {
                    prep_id: 41,
                    title: Some("Weekly sync".into()),
                    start: chrono::DateTime::from_timestamp_millis(NOW_MS + 8 * 60_000).unwrap(),
                },
                DuePrep {
                    prep_id: 42,
                    title: Some("Edge".into()),
                    start: chrono::DateTime::from_timestamp_millis(NOW_MS + 10 * 60_000).unwrap(),
                },
            ]
        );
    }

    #[test]
    fn due_preps_skip_cancelled_meetings() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(5), "status": "cancelled", "prep_id": 41 }
        ]});
        assert!(due_ids(&resp).is_empty());
    }

    #[test]
    fn due_preps_skip_meetings_the_user_declined() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(5), "prep_id": 41, "participants": [
                { "is_current_user": true, "attendance_status": "declined" }
            ]},
            { "id": 2, "start_at": at(5), "prep_id": 42, "participants": [
                { "is_current_user": false, "attendance_status": "declined" },
                { "is_current_user": true, "attendance_status": "accepted" }
            ]}
        ]});
        assert_eq!(due_ids(&resp), vec![42]);
    }

    #[test]
    fn due_preps_tolerate_a_missing_or_malformed_payload() {
        assert!(due_ids(&json!({})).is_empty());
        assert!(due_ids(&json!({ "meetings": [ { "prep_id": 41 } ] })).is_empty());
    }

    #[test]
    fn due_prep_body_names_the_meeting_and_its_local_start() {
        let tz = chrono::FixedOffset::west_opt(7 * 3600).unwrap();
        let start = chrono::DateTime::parse_from_rfc3339("2026-06-16T14:30:00-07:00")
            .unwrap()
            .with_timezone(&tz);
        assert_eq!(
            due_prep_body(Some("Weekly sync"), start),
            "Weekly sync starts at 2:30 PM."
        );
        assert_eq!(due_prep_body(None, start), "Your meeting starts at 2:30 PM.");
    }

    #[test]
    fn shown_ids_keep_only_the_last_day() {
        let stored = json!({
            "41": NOW_MS - 60_000,
            "42": NOW_MS - SHOWN_TTL_MS,
            "not-an-id": NOW_MS,
            "43": "yesterday"
        });
        assert_eq!(shown_ids_from(Some(&stored), NOW_MS), HashSet::from([41]));
        assert!(shown_ids_from(None, NOW_MS).is_empty());
        assert!(shown_ids_from(Some(&json!([41])), NOW_MS).is_empty());
    }

    #[test]
    fn with_shown_records_the_prep_and_drops_stale_entries() {
        let stored = json!({ "41": NOW_MS - 60_000, "42": NOW_MS - SHOWN_TTL_MS });
        assert_eq!(
            with_shown(Some(&stored), 43, NOW_MS),
            json!({ "41": NOW_MS - 60_000, "43": NOW_MS })
        );
        assert_eq!(with_shown(None, 43, NOW_MS), json!({ "43": NOW_MS }));
    }

    #[test]
    fn skips_when_current_meeting_is_auto_join_scheduled() {
        // Started 10 min ago (current), flagged for server-side auto-join.
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-10), "auto_join_scheduled": true }
        ]});
        assert!(current_meeting_auto_join_from(&resp, NOW_MS));
    }

    #[test]
    fn does_not_skip_when_current_meeting_is_not_flagged() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-10), "auto_join_scheduled": false }
        ]});
        assert!(!current_meeting_auto_join_from(&resp, NOW_MS));
    }

    #[test]
    fn flag_on_a_non_current_meeting_is_ignored() {
        // Started 2h ago (well past the +60min current window) — not current.
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-120), "auto_join_scheduled": true }
        ]});
        assert!(!current_meeting_auto_join_from(&resp, NOW_MS));
    }

    #[test]
    fn latest_starting_current_meeting_wins_on_overlap() {
        // Two overlapping current meetings; the later-starting one (not flagged)
        // is the active one, mirroring pickDefaultMeeting's tie-break.
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-50), "auto_join_scheduled": true },
            { "id": 2, "start_at": at(-2),  "auto_join_scheduled": false }
        ]});
        assert!(!current_meeting_auto_join_from(&resp, NOW_MS));
    }

    #[test]
    fn within_five_minute_lead_in_counts_as_current() {
        // Starts in 3 min — inside the 5-min lead-in, so it's already current.
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(3), "auto_join_scheduled": true }
        ]});
        assert!(current_meeting_auto_join_from(&resp, NOW_MS));
    }

    #[test]
    fn truthy_accepts_bool_number_and_string_forms() {
        assert!(truthy(Some(&json!(true))));
        assert!(truthy(Some(&json!(1))));
        assert!(truthy(Some(&json!("true"))));
        assert!(!truthy(Some(&json!(false))));
        assert!(!truthy(Some(&json!(0))));
        assert!(!truthy(None));
    }

    #[test]
    fn missing_or_empty_meetings_does_not_skip() {
        assert!(!current_meeting_auto_join_from(&json!({}), NOW_MS));
        assert!(!current_meeting_auto_join_from(&json!({ "meetings": [] }), NOW_MS));
    }

    #[test]
    fn meeting_switch_prompt_url_carries_the_seconds_and_switch_mode() {
        assert_eq!(
            super::meeting_switch_prompt_url(30, None),
            "/#/meeting-prompt?seconds=30&mode=switch"
        );
    }

    #[test]
    fn meeting_switch_prompt_url_encodes_the_subtitle_and_omits_when_empty() {
        assert_eq!(
            super::meeting_switch_prompt_url(30, Some("Q3 Plan & Review")),
            "/#/meeting-prompt?seconds=30&mode=switch&subtitle=Q3+Plan+%26+Review"
        );
        assert_eq!(
            super::meeting_switch_prompt_url(30, Some("")),
            "/#/meeting-prompt?seconds=30&mode=switch"
        );
    }

    // --- Ari presence: skip the countdown when the notetaker is in the call ---

    #[test]
    fn ari_joined_shows_the_notice_instead_of_the_prompt() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-10), "status": "joined", "title": "Standup" }
        ]});
        assert_eq!(
            start_decision_from(&resp, NOW_MS),
            StartDecision::AriPresent { joining: false, title: Some("Standup".into()) }
        );
    }

    #[test]
    fn ari_joining_shows_the_notice_and_tolerates_case_and_whitespace() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-1), "status": " Joining " }
        ]});
        assert_eq!(
            start_decision_from(&resp, NOW_MS),
            StartDecision::AriPresent { joining: true, title: None }
        );
    }

    #[test]
    fn ari_presence_wins_over_the_auto_join_flag() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-10), "status": "joined", "auto_join_scheduled": true }
        ]});
        assert_eq!(
            start_decision_from(&resp, NOW_MS),
            StartDecision::AriPresent { joining: false, title: None }
        );
    }

    #[test]
    fn auto_join_flag_without_ari_present_still_skips_silently() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-10), "status": "created", "auto_join_scheduled": true }
        ]});
        assert_eq!(start_decision_from(&resp, NOW_MS), StartDecision::SkipAutoJoin);
    }

    #[test]
    fn no_ari_and_no_flag_prompts_with_the_meeting_title() {
        let resp = json!({ "meetings": [
            { "id": 1, "start_at": at(-10), "status": "created", "title": "Standup" }
        ]});
        assert_eq!(
            start_decision_from(&resp, NOW_MS),
            StartDecision::Prompt { subtitle: Some("Standup".into()) }
        );
    }

    #[test]
    fn ari_joined_on_a_non_current_or_overlapped_meeting_is_ignored() {
        // Two hours ago: not current.
        let stale = json!({ "meetings": [
            { "id": 1, "start_at": at(-120), "status": "joined" }
        ]});
        assert_eq!(start_decision_from(&stale, NOW_MS), StartDecision::Prompt { subtitle: None });
        // Overlap: the later-starting meeting is the active one.
        let overlap = json!({ "meetings": [
            { "id": 1, "start_at": at(-50), "status": "joined" },
            { "id": 2, "start_at": at(-2),  "status": "created" }
        ]});
        assert_eq!(start_decision_from(&overlap, NOW_MS), StartDecision::Prompt { subtitle: None });
    }

    #[test]
    fn missing_meetings_prompts() {
        assert_eq!(start_decision_from(&json!({}), NOW_MS), StartDecision::Prompt { subtitle: None });
    }

    #[test]
    fn ari_notice_url_carries_mode_status_and_subtitle() {
        assert_eq!(
            super::ari_notice_url(6, true, Some("Q3 Plan & Review")),
            "/#/meeting-prompt?seconds=6&mode=ari&ari=joining&subtitle=Q3+Plan+%26+Review"
        );
        assert_eq!(
            super::ari_notice_url(6, false, None),
            "/#/meeting-prompt?seconds=6&mode=ari&ari=joined"
        );
    }
}
