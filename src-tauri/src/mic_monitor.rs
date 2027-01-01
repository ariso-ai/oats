//! Auto-trigger microphone monitor. Watches per-process input through Core
//! Audio on macOS or capture-endpoint sessions on Windows, excludes our own
//! PID, and feeds one shared debounced state machine. Detection requires both
//! an external mic-on AND system audio output active (ruling out in-person,
//! audio-only-from-the-device meetings); a sustained mic-off emits
//! `auto-record://stop`.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::meeting_notifications::PromptOutcome;

/// Time (ms) an external app must hold the mic before we start recording.
const START_DEBOUNCE_MS: u64 = 3_000;
/// Time (ms) the triggering apps must all stay released before we stop.
const STOP_DEBOUNCE_MS: u64 = 8_000;

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
}

#[derive(Debug, Default)]
enum Phase {
    #[default]
    Idle,
    Arming {
        since: u64,
    },
    Recording {
        trigger: HashSet<i32>,
    },
    Stopping {
        trigger: HashSet<i32>,
        since: u64,
    },
}

#[derive(Default)]
pub struct Machine {
    phase: Phase,
}

impl Machine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Advance one tick. `now` is a monotonic millisecond counter. `external`
    /// is the set of PIDs (excluding our own) currently running audio input.
    /// `system_audio_active` is whether any other process currently has sound
    /// coming out of the device. A meeting needs both: mic-only (e.g. an
    /// in-person meeting picked up ambient sound) or system-audio-only (e.g.
    /// music playing) must not arm detection. `recording_active` is whether
    /// any recording (manual or auto) is in progress. Returns an `Action`
    /// when a transition demands one.
    pub fn tick(
        &mut self,
        now: u64,
        external: &HashSet<i32>,
        system_audio_active: bool,
        recording_active: bool,
    ) -> Option<Action> {
        match &self.phase {
            Phase::Idle => {
                if !external.is_empty() && system_audio_active && !recording_active {
                    self.phase = Phase::Arming { since: now };
                }
                None
            }
            Phase::Arming { since } => {
                if external.is_empty() || !system_audio_active {
                    self.phase = Phase::Idle;
                    None
                } else if now.saturating_sub(*since) >= START_DEBOUNCE_MS {
                    if recording_active {
                        self.phase = Phase::Idle;
                        None
                    } else {
                        // Snapshot the triggering PIDs; only these decide when
                        // the meeting is over, so our own later capture (a new
                        // PID) never keeps it artificially alive.
                        self.phase = Phase::Recording {
                            trigger: external.clone(),
                        };
                        Some(Action::Start)
                    }
                } else {
                    None
                }
            }
            Phase::Recording { trigger } => {
                let alive = trigger.iter().any(|p| external.contains(p));
                if !alive {
                    self.phase = Phase::Stopping {
                        trigger: trigger.clone(),
                        since: now,
                    };
                }
                None
            }
            Phase::Stopping { trigger, since } => {
                let alive = trigger.iter().any(|p| external.contains(p));
                if alive {
                    self.phase = Phase::Recording {
                        trigger: trigger.clone(),
                    };
                    None
                } else if now.saturating_sub(*since) >= STOP_DEBOUNCE_MS {
                    self.phase = Phase::Idle;
                    Some(Action::Stop)
                } else {
                    None
                }
            }
        }
    }
}

/// Waveform-window launch parameters for a mic-monitor detection.
pub(crate) struct AutoRecordLaunch {
    pub meeting_id: Option<i64>,
    pub local_append_id: Option<String>,
    pub force_new: bool,
    pub auto: bool,
}

/// A detection means a *new* call just started, so the recorder always opens a
/// brand-new recording: no meeting attachment, no append target, and `force_new`
/// set so the local backend's 5-minute auto-append window can't silently merge
/// this call into an earlier one — including whichever meeting the user happens
/// to have open in the detail pane. Pure so the contract is unit-tested without
/// a running app. `force_new` is a no-op on the Ariso path (only the local
/// backend reads it), so this is effectively a local-mode guarantee.
fn auto_record_launch() -> AutoRecordLaunch {
    AutoRecordLaunch {
        meeting_id: None,
        local_append_id: None,
        force_new: true,
        auto: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pids(list: &[i32]) -> HashSet<i32> {
        list.iter().copied().collect()
    }

    #[test]
    fn auto_record_launches_a_brand_new_recording() {
        let launch = auto_record_launch();
        assert_eq!(
            launch.meeting_id, None,
            "a detection never attaches to a meeting"
        );
        assert_eq!(
            launch.local_append_id, None,
            "a detection has no explicit append target"
        );
        assert!(
            launch.auto,
            "the recorder must know this start was automatic"
        );
        assert!(
            launch.force_new,
            "a detection is a new call: it must never auto-append into an earlier recording"
        );
        // Compose through the real URL builder so a regression at the decision
        // point fails here, not just a re-read of the struct field.
        assert_eq!(
            crate::commands::waveform_url(
                launch.meeting_id,
                launch.auto,
                launch.local_append_id.as_deref(),
                launch.force_new,
            ),
            "/#/waveform?forceNew=1&auto=1"
        );
    }

    #[test]
    fn newer_start_or_stop_invalidates_an_in_flight_start() {
        let mgr = MicMonitorManager::new();
        let call1 = mgr.bump_generation();
        assert!(mgr.is_current(call1));
        // Call 1 ends while its meetings lookup is still pending.
        mgr.bump_generation();
        assert!(!mgr.is_current(call1), "a Stop makes the pending start stale");
        // Call 2 is detected; only its start is current.
        let call2 = mgr.bump_generation();
        assert!(!mgr.is_current(call1));
        assert!(mgr.is_current(call2));
    }

    #[test]
    fn a_record_click_is_honoured_after_the_call_goes_stale() {
        // Muting can release the mic and fire Stop while the prompt is still up;
        // the user's click must still open the recorder.
        assert!(should_record(PromptOutcome::Chosen(true), false));
    }

    #[test]
    fn an_unanswered_prompt_only_records_while_its_call_is_current() {
        assert!(should_record(PromptOutcome::Default(true), true));
        assert!(!should_record(PromptOutcome::Default(true), false));
    }

    #[test]
    fn a_dismissed_or_default_off_prompt_never_records() {
        for current in [true, false] {
            assert!(!should_record(PromptOutcome::Chosen(false), current));
            assert!(!should_record(PromptOutcome::Default(false), current));
        }
    }

    #[test]
    fn monitor_runs_only_when_supported_and_the_microphone_is_enabled() {
        use serde_json::Value;
        // Mic on (explicitly, or the unset first-run default) → detect.
        assert!(monitor_desired(true, Some(&Value::Bool(true))));
        assert!(monitor_desired(true, None));
        // Mic toggled off in Settings → no detection, so no prompt.
        assert!(!monitor_desired(true, Some(&Value::Bool(false))));
        // Unsupported OS never runs, whatever the setting.
        assert!(!monitor_desired(false, Some(&Value::Bool(true))));
        assert!(!monitor_desired(false, None));
    }

    #[test]
    fn brief_blip_does_not_start() {
        let mut m = Machine::new();
        assert_eq!(m.tick(0, &pids(&[42]), true, false), None); // -> Arming
        // Mic released before the 3s debounce elapses.
        assert_eq!(m.tick(1_000, &pids(&[]), true, false), None); // -> Idle
        assert_eq!(m.tick(5_000, &pids(&[]), true, false), None);
    }

    #[test]
    fn sustained_mic_starts_after_debounce() {
        let mut m = Machine::new();
        assert_eq!(m.tick(0, &pids(&[42]), true, false), None); // Arming
        assert_eq!(m.tick(2_000, &pids(&[42]), true, false), None); // still arming
        assert_eq!(m.tick(3_000, &pids(&[42]), true, false), Some(Action::Start));
    }

    #[test]
    fn mic_alone_never_arms() {
        let mut m = Machine::new();
        // Microphone active but no system audio output (e.g. an in-person
        // meeting): must never arm, however long the mic stays on.
        assert_eq!(m.tick(0, &pids(&[42]), false, false), None);
        assert_eq!(m.tick(3_000, &pids(&[42]), false, false), None);
        assert_eq!(m.tick(60_000, &pids(&[42]), false, false), None);
    }

    #[test]
    fn system_audio_alone_never_arms() {
        let mut m = Machine::new();
        // System audio playing but no external mic input: must never arm.
        assert_eq!(m.tick(0, &pids(&[]), true, false), None);
        assert_eq!(m.tick(3_000, &pids(&[]), true, false), None);
        assert_eq!(m.tick(60_000, &pids(&[]), true, false), None);
    }

    #[test]
    fn system_audio_dropping_during_arming_cancels() {
        let mut m = Machine::new();
        assert_eq!(m.tick(0, &pids(&[42]), true, false), None); // Arming
        // System audio stops before the debounce elapses, mic stays on.
        assert_eq!(m.tick(1_000, &pids(&[42]), false, false), None); // -> Idle
        assert_eq!(m.tick(4_000, &pids(&[42]), false, false), None); // still no start
    }

    #[test]
    fn active_recording_suppresses_start() {
        let mut m = Machine::new();
        // recording_active true keeps us out of Arming entirely.
        assert_eq!(m.tick(0, &pids(&[42]), true, true), None);
        assert_eq!(m.tick(3_000, &pids(&[42]), true, true), None);
    }

    #[test]
    fn process_tree_collects_all_descendants_only() {
        // 10 = oats; 20 = WebView2 browser; 30 = its audio utility process;
        // 40 = an unrelated app; 0 = the idle process, its own parent.
        let processes = [(0, 0), (10, 1), (20, 10), (30, 20), (40, 1)];
        assert_eq!(process_tree(10, &processes), HashSet::from([10, 20, 30]));
        assert_eq!(process_tree(0, &processes), HashSet::from([0]));
    }

    #[test]
    fn stops_after_trigger_pids_release() {
        let mut m = Machine::new();
        m.tick(0, &pids(&[42]), true, false);
        assert_eq!(m.tick(3_000, &pids(&[42]), true, false), Some(Action::Start));
        // Our own capture appears as a new PID — must be ignored.
        assert_eq!(m.tick(4_000, &pids(&[42, 99]), true, false), None);
        // Trigger app releases; only PID 99 (ours) remains.
        assert_eq!(m.tick(5_000, &pids(&[99]), true, false), None); // -> Stopping
        assert_eq!(m.tick(13_000, &pids(&[99]), true, false), Some(Action::Stop));
    }

    #[test]
    fn reacquire_during_stopping_cancels_stop() {
        let mut m = Machine::new();
        m.tick(0, &pids(&[42]), true, false);
        m.tick(3_000, &pids(&[42]), true, false); // Start
        m.tick(4_000, &pids(&[]), true, false); // Stopping
        // Trigger app comes back before the 8s stop debounce.
        assert_eq!(m.tick(6_000, &pids(&[42]), true, false), None); // -> Recording
        assert_eq!(m.tick(20_000, &pids(&[42]), true, false), None); // stays recording
    }

    #[test]
    fn reset_machine_rearms_for_next_back_to_back_call() {
        let mut m = Machine::new();
        m.tick(0, &pids(&[42]), true, false);
        assert_eq!(m.tick(3_000, &pids(&[42]), true, false), Some(Action::Start)); // Recording
        // Same app holds the mic across the call boundary: no stop fires, and the
        // machine is stuck in Recording.
        assert_eq!(m.tick(4_000, &pids(&[42]), true, false), None);
        // request_mic_monitor_rearm replaces the machine with a fresh one while the
        // recorder is now stopped (recording_active == false). It re-arms on the
        // still-held mic and starts a SEPARATE recording for call B.
        m = Machine::new();
        assert_eq!(m.tick(5_000, &pids(&[42]), true, false), None); // Idle -> Arming
        assert_eq!(m.tick(8_000, &pids(&[42]), true, false), Some(Action::Start));
    }
}

/// PIDs (excluding our own) currently running audio input, via the native audio
/// session API. Returns an empty set when the endpoint cannot be queried.
fn external_input_pids() -> HashSet<i32> {
    #[cfg(target_os = "macos")]
    {
        coreaudio::external_input_pids(std::process::id() as i32)
    }
    #[cfg(target_os = "windows")]
    {
        windows_audio::external_input_pids(std::process::id() as i32)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        HashSet::new()
    }
}

/// Whether any other process currently has sound coming out of the device
/// (system audio output). Returns `false` when the endpoint cannot be
/// queried.
fn system_audio_active() -> bool {
    #[cfg(target_os = "macos")]
    {
        coreaudio::system_audio_active(std::process::id() as i32)
    }
    #[cfg(target_os = "windows")]
    {
        windows_audio::system_audio_active(std::process::id())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// `root` plus every process descending from it, given `(pid, parent_pid)`
/// pairs. Used on Windows to exclude our own WebView2 children, which play
/// library audio from processes other than ours.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn process_tree(root: u32, processes: &[(u32, u32)]) -> HashSet<u32> {
    let mut tree = HashSet::from([root]);
    let mut frontier = vec![root];
    while let Some(parent) = frontier.pop() {
        for &(pid, ppid) in processes {
            if ppid == parent && pid != parent && tree.insert(pid) {
                frontier.push(pid);
            }
        }
    }
    tree
}

/// Whether the per-process input API (macOS 14.4+) is available at runtime.
pub fn is_supported() -> bool {
    #[cfg(target_os = "macos")]
    {
        coreaudio::is_supported()
    }
    #[cfg(target_os = "windows")]
    {
        // Windows 11 always exposes endpoint audio sessions. Device absence is
        // transient and handled by the polling query, not a product capability.
        true
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

const POLL_INTERVAL: Duration = Duration::from_secs(1);
const SETTINGS_PATH: &str = "settings.json";
const ENABLED_KEY: &str = "autoRecordEnabled";
/// Settings → Microphone. Shared with the frontend's recording-source toggles.
const MIC_KEY: &str = "recordMicEnabled";

/// Holds the running monitor task (if any) plus a re-arm request flag. The flag
/// is set by `request_mic_monitor_rearm` and consumed by `run_loop` to reset the
/// state machine — needed because a continuous-mic back-to-back transition never
/// releases the trigger PIDs, so the machine would otherwise stay stuck in
/// `Recording` and never start the next call.
#[derive(Default)]
pub struct MicMonitorManager {
    handle: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    rearm: AtomicBool,
    /// Bumped on every `Start`/`Stop`. A spawned start task captures the value
    /// and bails after its awaits if it changed, so a slow meetings lookup for
    /// an ended call can't prompt (or auto-record) on top of a later call.
    start_generation: AtomicU64,
}

impl MicMonitorManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Invalidate any in-flight start task and return the new generation.
    fn bump_generation(&self) -> u64 {
        self.start_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Whether `generation` is still the latest Start (no newer Start/Stop).
    fn is_current(&self, generation: u64) -> bool {
        self.start_generation.load(Ordering::SeqCst) == generation
    }
}

/// Whether a finished prompt should open the recorder. `current` is whether the
/// call that raised it is still the latest one.
fn should_record(outcome: PromptOutcome, current: bool) -> bool {
    match outcome {
        // The mic can be released mid-call (e.g. on mute), so a stale call isn't
        // proof the user is done: an explicit click always wins.
        PromptOutcome::Chosen(record) => record,
        PromptOutcome::Default(record) => record && current,
    }
}

/// Whether auto-record is enabled (unset means true, unreadable false). It doesn't gate the
/// monitor — on detection it always prompts — so this only decides the
/// no-response default (and the prompt's primary button): enabled → start
/// recording when the prompt times out; disabled → skip. Read fresh per
/// detection so a settings toggle takes effect without restarting the monitor.
fn enabled(app: &AppHandle) -> bool {
    use tauri_plugin_store::StoreExt;
    match app.store(SETTINGS_PATH) {
        Ok(store) => !matches!(store.get(ENABLED_KEY), Some(serde_json::Value::Bool(false))),
        Err(_) => false,
    }
}

/// Whether the monitor should run: the OS must support per-process input
/// detection and Settings → Microphone must be on. An unset value counts as on,
/// matching the frontend's first-run default. Pure so it's unit-tested.
fn monitor_desired(supported: bool, mic_setting: Option<&serde_json::Value>) -> bool {
    supported && !matches!(mic_setting, Some(serde_json::Value::Bool(false)))
}

/// The raw Settings → Microphone value, or `None` if unset (treated as on). An
/// unreadable store reports off, since it may be hiding an opt-out.
fn mic_setting(app: &AppHandle) -> Option<serde_json::Value> {
    use tauri_plugin_store::StoreExt;
    match app.store(SETTINGS_PATH) {
        Ok(store) => store.get(MIC_KEY),
        Err(_) => Some(serde_json::Value::Bool(false)),
    }
}

/// Start the monitor when `monitor_desired` holds; otherwise stop it. The
/// Microphone toggle gates detection (mic off → no prompt); the auto-record
/// setting only sets the prompt's timeout default. Safe to call repeatedly
/// (startup, settings toggle).
pub async fn sync(app: &AppHandle) {
    let desired = monitor_desired(is_supported(), mic_setting(app).as_ref());
    let mgr = app.state::<MicMonitorManager>();
    let mut guard = mgr.handle.lock().unwrap();
    if !desired {
        if let Some(h) = guard.take() {
            h.abort();
        }
        return;
    }
    if guard.is_some() {
        return;
    }
    let app = app.clone();
    *guard = Some(tauri::async_runtime::spawn(async move {
        run_loop(app).await;
    }));
}

async fn run_loop(app: AppHandle) {
    let mut machine = Machine::new();
    let mut elapsed: u64 = 0;
    loop {
        // A re-arm request (e.g. after a meeting-end stop) resets the machine so
        // it can start a fresh recording for the next call even when the mic was
        // never released.
        if app
            .state::<MicMonitorManager>()
            .rearm
            .swap(false, Ordering::SeqCst)
        {
            machine = Machine::new();
        }
        let external = external_input_pids();
        let system_audio = system_audio_active();
        let recording_active = app
            .state::<crate::recording_state::RecordingState>()
            .is_active();
        if let Some(action) = machine.tick(elapsed, &external, system_audio, recording_active) {
            match action {
                Action::Start => {
                    // Prompt the user (Record/Dismiss, 10s) before recording.
                    // The default when they don't answer follows the setting:
                    // on → record, off → skip. Spawned so the poll loop keeps
                    // running during the prompt; the machine is already in its
                    // Recording phase so no second prompt fires for this meeting.
                    let app2 = app.clone();
                    let default_record = enabled(&app2);
                    let generation = app.state::<MicMonitorManager>().bump_generation();
                    tauri::async_runtime::spawn(async move {
                        use crate::meeting_notifications::{StartDecision, start_decision};
                        // An Ariso notetaker records this meeting — don't
                        // double-record. If Ari is joining or already in the
                        // call, say so instead of counting down; if it's only
                        // scheduled to auto-join, skip silently.
                        let decision = start_decision(&app2).await;
                        // The lookup can take up to its HTTP timeout; if this call
                        // ended (or a newer one was detected) meanwhile, this
                        // decision is stale — drop it rather than prompt for the
                        // wrong call.
                        if !app2.state::<MicMonitorManager>().is_current(generation) {
                            return;
                        }
                        let subtitle = match decision {
                            StartDecision::AriPresent { joining, title } => {
                                crate::meeting_notifications::show_ari_notice(
                                    &app2, joining, title,
                                )
                                .await;
                                return;
                            }
                            StartDecision::SkipAutoJoin => return,
                            StartDecision::Prompt { subtitle } => subtitle,
                        };
                        // Local backend: recording is never blocked on model
                        // state. Nudge any missing download in the background
                        // and fall through to the normal record prompt exactly
                        // as when models are already ready. Ariso path is
                        // unaffected.
                        if crate::commands::active_backend(&app2) == "local"
                            && !crate::commands::local_models_ready()
                        {
                            crate::commands::request_local_model_downloads(&app2);
                        }
                        let outcome = crate::meeting_notifications::prompt_auto_record(
                            &app2,
                            subtitle,
                            default_record,
                        )
                        .await;
                        // A manual recording may have started during the prompt;
                        // don't stack a second recorder on top of it. Also bail if
                        // Settings → Microphone was disabled while the prompt was
                        // showing — this detached task outlives run_loop, which is
                        // what `sync` aborts on toggle-off.
                        // The call may also have ended or been superseded during
                        // the (up to 10s) prompt: `should_record` then drops the
                        // timeout default but still honours a click.
                        let current = app2.state::<MicMonitorManager>().is_current(generation);
                        if should_record(outcome, current)
                            && monitor_desired(is_supported(), mic_setting(&app2).as_ref())
                            && !app2
                                .state::<crate::recording_state::RecordingState>()
                                .is_active()
                        {
                            let app_main = app2.clone();
                            let launch = auto_record_launch();
                            let _ = app2.run_on_main_thread(move || {
                                if let Err(e) = crate::commands::open_waveform_window(
                                    &app_main,
                                    launch.meeting_id,
                                    launch.local_append_id,
                                    launch.force_new,
                                    launch.auto,
                                ) {
                                    eprintln!("mic-monitor: failed to open recorder window: {e}");
                                }
                            });
                        }
                    });
                }
                Action::Stop => {
                    app.state::<MicMonitorManager>().bump_generation();
                    let _ = app.emit("auto-record://stop", ());
                }
            }
        }
        tokio::time::sleep(POLL_INTERVAL).await;
        elapsed = elapsed.saturating_add(POLL_INTERVAL.as_millis() as u64);
    }
}

#[tauri::command]
pub async fn sync_auto_record(app: AppHandle) -> Result<(), String> {
    sync(&app).await;
    Ok(())
}

#[tauri::command]
pub fn auto_record_supported() -> bool {
    is_supported()
}

/// Reset the mic monitor so it re-arms for the next call. Called by the recorder
/// window after a meeting-end "Stop" so a back-to-back call records separately.
#[tauri::command]
pub fn request_mic_monitor_rearm(app: AppHandle) {
    app.state::<MicMonitorManager>()
        .rearm
        .store(true, Ordering::SeqCst);
}

#[cfg(target_os = "windows")]
mod windows_audio {
    use std::collections::HashSet;
    use wasapi::{
        DeviceEnumerator, Direction, SessionState, deinitialize, initialize_mta,
    };

    /// Enumerate active sessions on the default capture endpoint. Conference
    /// apps that hold the microphone own an active capture session; render-only
    /// playback sessions live on a different endpoint and do not trigger this.
    pub fn external_input_pids(our_pid: i32) -> HashSet<i32> {
        let hr = initialize_mta();
        if hr.is_err() {
            return HashSet::new();
        }

        let result = query_external_input_pids(our_pid).unwrap_or_default();
        // SAFETY: balances the successful `initialize_mta` above on this thread;
        // the query owns and drops every COM object before returning.
        unsafe { deinitialize() };
        result
    }

    fn query_external_input_pids(our_pid: i32) -> Result<HashSet<i32>, String> {
        let enumerator = DeviceEnumerator::new().map_err(|e| e.to_string())?;
        let device = enumerator
            .get_default_device(Direction::Capture)
            .map_err(|e| e.to_string())?;
        let manager = device
            .get_iaudiosessionmanager()
            .map_err(|e| e.to_string())?;
        let sessions = manager
            .get_audiosessionenumerator()
            .map_err(|e| e.to_string())?;
        let mut pids = HashSet::new();

        for index in 0..sessions.get_count().map_err(|e| e.to_string())? {
            let Ok(session) = sessions.get_session(index) else {
                continue;
            };
            if session.get_state().ok() != Some(SessionState::Active) {
                continue;
            }
            let Ok(pid) = session.get_process_id() else {
                continue;
            };
            let Ok(pid) = i32::try_from(pid) else {
                continue;
            };
            if pid > 0 && pid != our_pid {
                pids.insert(pid);
            }
        }
        Ok(pids)
    }

    /// Whether any session on the default render (playback) endpoint is
    /// active and owned by another app, i.e. sound is coming out of the
    /// device. Skips the shared System Sounds session (pid 0) and our own
    /// process tree, so library playback in oats' WebView2 doesn't count.
    pub fn system_audio_active(our_pid: u32) -> bool {
        let hr = initialize_mta();
        if hr.is_err() {
            return false;
        }

        let excluded = super::process_tree(our_pid, &process_list());
        let result = query_output_active(&excluded).unwrap_or(false);
        // SAFETY: balances the successful `initialize_mta` above on this thread;
        // the query owns and drops every COM object before returning.
        unsafe { deinitialize() };
        result
    }

    fn query_output_active(excluded: &HashSet<u32>) -> Result<bool, String> {
        let enumerator = DeviceEnumerator::new().map_err(|e| e.to_string())?;
        let device = enumerator
            .get_default_device(Direction::Render)
            .map_err(|e| e.to_string())?;
        let manager = device
            .get_iaudiosessionmanager()
            .map_err(|e| e.to_string())?;
        let sessions = manager
            .get_audiosessionenumerator()
            .map_err(|e| e.to_string())?;

        for index in 0..sessions.get_count().map_err(|e| e.to_string())? {
            let Ok(session) = sessions.get_session(index) else {
                continue;
            };
            if session.get_state().ok() != Some(SessionState::Active) {
                continue;
            }
            let Ok(pid) = session.get_process_id() else {
                continue;
            };
            if pid != 0 && !excluded.contains(&pid) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `(pid, parent_pid)` for every running process; empty if the snapshot
    /// fails, which only loses the child exclusion, not our own pid.
    fn process_list() -> Vec<(u32, u32)> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        };

        let mut processes = Vec::new();
        let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
            return processes;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = unsafe { Process32FirstW(snapshot, &mut entry) };
        while next.is_ok() {
            processes.push((entry.th32ProcessID, entry.th32ParentProcessID));
            next = unsafe { Process32NextW(snapshot, &mut entry) };
        }
        let _ = unsafe { CloseHandle(snapshot) };
        processes
    }
}

#[cfg(target_os = "macos")]
mod coreaudio {
    use std::collections::HashSet;
    use std::ffi::c_void;

    type OSStatus = i32;
    type AudioObjectID = u32;

    const SYSTEM_OBJECT: AudioObjectID = 1; // kAudioObjectSystemObject
    const SCOPE_GLOBAL: u32 = fourcc(b"glob"); // kAudioObjectPropertyScopeGlobal
    const ELEMENT_MAIN: u32 = 0; // kAudioObjectPropertyElementMain
    const PROCESS_OBJECT_LIST: u32 = fourcc(b"prs#"); // kAudioHardwarePropertyProcessObjectList
    const PROCESS_PID: u32 = fourcc(b"ppid"); // kAudioProcessPropertyPID
    const IS_RUNNING_INPUT: u32 = fourcc(b"piri"); // kAudioProcessPropertyIsRunningInput (14.4+)
    const IS_RUNNING_OUTPUT: u32 = fourcc(b"piro"); // kAudioProcessPropertyIsRunningOutput (14.4+)

    const fn fourcc(s: &[u8; 4]) -> u32 {
        ((s[0] as u32) << 24) | ((s[1] as u32) << 16) | ((s[2] as u32) << 8) | (s[3] as u32)
    }

    #[repr(C)]
    struct AudioObjectPropertyAddress {
        selector: u32,
        scope: u32,
        element: u32,
    }

    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectGetPropertyDataSize(
            object: AudioObjectID,
            address: *const AudioObjectPropertyAddress,
            qualifier_size: u32,
            qualifier: *const c_void,
            out_size: *mut u32,
        ) -> OSStatus;

        fn AudioObjectGetPropertyData(
            object: AudioObjectID,
            address: *const AudioObjectPropertyAddress,
            qualifier_size: u32,
            qualifier: *const c_void,
            io_size: *mut u32,
            out_data: *mut c_void,
        ) -> OSStatus;
    }

    fn global_address(selector: u32) -> AudioObjectPropertyAddress {
        AudioObjectPropertyAddress {
            selector,
            scope: SCOPE_GLOBAL,
            element: ELEMENT_MAIN,
        }
    }

    fn process_object_list() -> Option<Vec<AudioObjectID>> {
        let addr = global_address(PROCESS_OBJECT_LIST);
        let mut size: u32 = 0;
        let status = unsafe {
            AudioObjectGetPropertyDataSize(SYSTEM_OBJECT, &addr, 0, std::ptr::null(), &mut size)
        };
        if status != 0 {
            return None;
        }
        let count = size as usize / std::mem::size_of::<AudioObjectID>();
        let mut ids: Vec<AudioObjectID> = vec![0; count];
        if count == 0 {
            return Some(ids);
        }
        let status = unsafe {
            AudioObjectGetPropertyData(
                SYSTEM_OBJECT,
                &addr,
                0,
                std::ptr::null(),
                &mut size,
                ids.as_mut_ptr() as *mut c_void,
            )
        };
        if status != 0 {
            return None;
        }
        Some(ids)
    }

    fn read_u32(object: AudioObjectID, selector: u32) -> Option<u32> {
        let addr = global_address(selector);
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let mut value: u32 = 0;
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                &addr,
                0,
                std::ptr::null(),
                &mut size,
                &mut value as *mut u32 as *mut c_void,
            )
        };
        if status != 0 {
            None
        } else {
            Some(value)
        }
    }

    pub fn external_input_pids(our_pid: i32) -> HashSet<i32> {
        let mut set = HashSet::new();
        let Some(objects) = process_object_list() else {
            return set;
        };
        for obj in objects {
            if read_u32(obj, IS_RUNNING_INPUT).unwrap_or(0) == 0 {
                continue;
            }
            if let Some(pid) = read_u32(obj, PROCESS_PID).map(|v| v as i32) {
                if pid > 0 && pid != our_pid {
                    set.insert(pid);
                }
            }
        }
        set
    }

    /// Whether any other process has sound currently coming out of the
    /// device.
    pub fn system_audio_active(our_pid: i32) -> bool {
        let Some(objects) = process_object_list() else {
            return false;
        };
        for obj in objects {
            if read_u32(obj, IS_RUNNING_OUTPUT).unwrap_or(0) == 0 {
                continue;
            }
            if let Some(pid) = read_u32(obj, PROCESS_PID).map(|v| v as i32) {
                if pid > 0 && pid != our_pid {
                    return true;
                }
            }
        }
        false
    }

    /// Probe availability: the process-object-list selector is 14.0+, and the
    /// IsRunningInput property is 14.4+. If either read fails the API is
    /// unavailable on this OS and the monitor must stay off.
    pub fn is_supported() -> bool {
        let Some(objects) = process_object_list() else {
            return false;
        };
        match objects.first() {
            Some(&obj) => read_u32(obj, IS_RUNNING_INPUT).is_some(),
            // No audio processes to probe right now — the list call succeeded,
            // which already requires 14.0+; treat as supported.
            None => true,
        }
    }
}
