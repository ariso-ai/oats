//! Which Ariso workspace (organization) the session belongs to, and switching it.
//!
//! The server ties a session to one organization, so switching means swapping
//! the session token. The new token arrives only as a cookie and is read here,
//! never handed to a webview.

use std::collections::HashMap;
use std::sync::Mutex;

use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::commands::{
    active_backend, api_base_url, get_session_org, get_session_token, http_client,
    org_id_from_me, remember_session_org, replace_session, session_token_from_cookies,
};

/// Tells every window that the session now belongs to another workspace, so
/// anything loaded from the previous one must go.
const WORKSPACE_CHANGED_EVENT: &str = "workspace://changed";

/// Returned when a recording or upload is in the way. The frontend matches it.
const SWITCH_BUSY: &str = "workspace-switch-busy";

const HTTP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Pending-upload retries in flight, by window label. A retry makes several
/// requests, so a switch between them would split it across two workspaces.
#[derive(Default)]
pub struct UploadLeases(Mutex<HashMap<String, u32>>);

impl UploadLeases {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, u32>> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn begin(&self, label: &str) {
        *self.lock().entry(label.to_string()).or_insert(0) += 1;
    }

    fn end(&self, label: &str) {
        let mut leases = self.lock();
        if let Some(count) = leases.get_mut(label) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                leases.remove(label);
            }
        }
    }

    /// Drop every lease a destroyed window left behind.
    pub fn release_window(&self, label: &str) {
        self.lock().remove(label);
    }
}

fn recorder_busy(app: &AppHandle) -> bool {
    // The recorder window outlives capture: it also owns the upload and retry.
    app.get_webview_window("waveform").is_some()
        || app
            .state::<crate::recording_state::RecordingState>()
            .window_claimed()
}

/// The membership id is numeric but may be too big for a JS number, so it
/// travels as a string.
fn valid_mapping_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())
}

/// Ask the server to switch; returns the new session token.
async fn request_switch(
    base_url: &str,
    token: &str,
    org_id: &str,
    mapping_id: &str,
) -> Result<String, String> {
    let response = http_client()
        .post(format!("{base_url}/users/switch-organization"))
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .json(&json!({ "orgUserMappingId": mapping_id, "orgId": org_id }))
        .timeout(HTTP_TIMEOUT)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("API returned {}", response.status().as_u16()));
    }
    let new_token = session_token_from_cookies(response.headers())
        .ok_or("The server did not return a session")?;
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if body.get("orgId").and_then(Value::as_str) != Some(org_id) {
        return Err("The server switched to a different workspace".into());
    }
    Ok(new_token)
}

/// Switch the session to another of the user's workspaces.
#[tauri::command]
pub async fn switch_workspace(
    app: AppHandle,
    org_id: String,
    mapping_id: String,
) -> Result<(), String> {
    // Local mode makes no Ariso requests.
    if active_backend(&app) == "local" {
        return Err("Workspaces are unavailable on the Local backend".into());
    }
    if org_id.is_empty() || !valid_mapping_id(&mapping_id) {
        return Err("Invalid workspace".into());
    }
    let token = get_session_token(&app).ok_or("Not signed in")?;
    let leases = app.state::<UploadLeases>();
    if recorder_busy(&app) || !leases.lock().is_empty() {
        return Err(SWITCH_BUSY.into());
    }

    let new_token = request_switch(&api_base_url(), &token, &org_id, &mapping_id).await?;

    {
        // Re-checked under the lock: a recording or upload that started during
        // the request began in the old workspace and must finish there.
        let active = leases.lock();
        if recorder_busy(&app) || !active.is_empty() {
            return Err(SWITCH_BUSY.into());
        }
        // A sign-out or another sign-in meanwhile wins.
        if get_session_token(&app).as_deref() != Some(token.as_str()) {
            return Err("The session changed during the switch".into());
        }
        replace_session(&app, &new_token, &org_id)?;
    }

    // Its rows are meetings from the old workspace.
    if let Some(picker) = app.get_webview_window("meeting-picker") {
        let _ = picker.close();
    }
    // `sync` leaves a running notifications loop alone, and that loop is
    // subscribed to the old workspace's channel.
    crate::meeting_notifications::stop(&app);
    crate::meeting_notifications::sync(&app).await;
    crate::tray_meeting::sync(&app);
    let _ = app.emit(WORKSPACE_CHANGED_EVENT, ());
    Ok(())
}

/// The session's organization id as last learned. Never touches the network.
#[tauri::command]
pub async fn session_workspace_id(app: AppHandle) -> Option<String> {
    get_session_org(&app)
}

pub(crate) async fn fetch_session_org(app: &AppHandle) -> Result<String, String> {
    let token = get_session_token(app).ok_or("Not signed in")?;
    let response = http_client()
        .get(format!("{}/auth/me", api_base_url()))
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(CONTENT_TYPE, "application/json")
        .timeout(HTTP_TIMEOUT)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("API returned {}", response.status().as_u16()));
    }
    let me: Value = response.json().await.map_err(|e| e.to_string())?;
    remember_session_org(app, &token, &me);
    // Only this token's own answer: the stored org may belong to a session
    // that replaced it while the request was in flight.
    if get_session_token(app).as_deref() != Some(token.as_str()) {
        return Err("The session changed during the lookup".into());
    }
    org_id_from_me(&me).ok_or_else(|| "The session has no workspace".into())
}

/// Hold off workspace switches while this window retries pending uploads, and
/// return the workspace they will land in. Pair with `end_pending_upload`.
#[tauri::command]
pub async fn begin_pending_upload(window: WebviewWindow) -> Result<String, String> {
    let app = window.app_handle();
    if active_backend(app) == "local" {
        return Err("Uploads are unavailable on the Local backend".into());
    }
    let leases = app.state::<UploadLeases>();
    // Taken before reading the workspace, so it can't change in between.
    leases.begin(window.label());
    let org = match get_session_org(app) {
        Some(org) => Ok(org),
        None => fetch_session_org(app).await,
    };
    if org.is_err() {
        leases.end(window.label());
    }
    org
}

#[tauri::command]
pub async fn end_pending_upload(window: WebviewWindow) {
    window
        .app_handle()
        .state::<UploadLeases>()
        .end(window.label());
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Serve one canned response; resolves to its base URL and the request seen.
    async fn serve(response: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = tokio::spawn(async move {
            let (mut conn, _) = listener.accept().await.unwrap();
            let mut request = String::new();
            let mut buf = [0u8; 4096];
            while !request.ends_with('}') {
                let n = conn.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                request.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
            conn.write_all(response.as_bytes()).await.unwrap();
            request
        });
        (base, seen)
    }

    #[tokio::test]
    async fn switch_returns_the_token_from_the_session_cookie() {
        let (base, seen) = serve(
            "HTTP/1.1 200 OK\r\nSet-Cookie: session_token=new-token; Path=/; HttpOnly\r\n\
             Set-Cookie: session_expires=1; Path=/\r\nContent-Length: 32\r\n\
             Connection: close\r\n\r\n{\"success\":true,\"orgId\":\"org-b\"}",
        )
        .await;
        let token = request_switch(&base, "old-token", "org-b", "12").await.unwrap();
        assert_eq!(token, "new-token");
        let request = seen.await.unwrap();
        assert!(request.starts_with("POST /users/switch-organization "));
        assert!(request.contains("Bearer old-token"));
        assert!(request.contains(r#""orgUserMappingId":"12""#));
        assert!(request.contains(r#""orgId":"org-b""#));
    }

    #[tokio::test]
    async fn switch_fails_on_an_error_status() {
        let (base, _seen) = serve(
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
        )
        .await;
        let error = request_switch(&base, "t", "org-b", "12").await.unwrap_err();
        assert_eq!(error, "API returned 403");
    }

    #[tokio::test]
    async fn switch_fails_without_a_session_cookie() {
        let (base, _seen) = serve(
            "HTTP/1.1 200 OK\r\nContent-Length: 17\r\nConnection: close\r\n\r\n{\"orgId\":\"org-b\"}",
        )
        .await;
        assert!(request_switch(&base, "t", "org-b", "12").await.is_err());
    }

    #[tokio::test]
    async fn switch_fails_when_the_server_names_another_workspace() {
        let (base, _seen) = serve(
            "HTTP/1.1 200 OK\r\nSet-Cookie: session_token=n\r\nContent-Length: 17\r\n\
             Connection: close\r\n\r\n{\"orgId\":\"org-z\"}",
        )
        .await;
        assert!(request_switch(&base, "t", "org-b", "12").await.is_err());
    }

    #[test]
    fn mapping_ids_are_digits_only() {
        assert!(valid_mapping_id("138"));
        assert!(!valid_mapping_id(""));
        assert!(!valid_mapping_id("1e3"));
        assert!(!valid_mapping_id("-1"));
    }

    #[test]
    fn leases_are_counted_per_window_and_released_with_it() {
        let leases = UploadLeases::default();
        leases.begin("library");
        leases.begin("library");
        leases.end("library");
        assert!(!leases.lock().is_empty());
        leases.end("library");
        assert!(leases.lock().is_empty());
        leases.end("library"); // unpaired: harmless

        leases.begin("library");
        leases.release_window("library");
        assert!(leases.lock().is_empty());
    }
}
