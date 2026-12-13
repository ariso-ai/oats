<template>
  <div class="onboarding">
    <template v-if="step === 'signin'">
      <img class="logo" src="../assets/oats-light.png" alt="oats" />
      <h1 class="heading">Welcome to oats</h1>
      <p class="subheading">Sign in to sync your meetings and notes across devices.</p>

      <button
        :disabled="isSigningIn"
        class="google-btn"
        @click="handleSignIn('google')"
      >
        <svg class="google-icon" viewBox="0 0 24 24" aria-hidden="true">
          <path fill="#4285F4" d="M22.56 12.25c0-.78-.07-1.53-.2-2.25H12v4.26h5.92c-.26 1.37-1.04 2.53-2.21 3.31v2.77h3.57c2.08-1.92 3.28-4.74 3.28-8.09z" />
          <path fill="#34A853" d="M12 23c2.97 0 5.46-.98 7.28-2.66l-3.57-2.77c-.98.66-2.23 1.06-3.71 1.06-2.86 0-5.29-1.93-6.16-4.53H2.18v2.84C3.99 20.53 7.7 23 12 23z" />
          <path fill="#FBBC05" d="M5.84 14.09c-.22-.66-.35-1.36-.35-2.09s.13-1.43.35-2.09V7.07H2.18C1.43 8.55 1 10.22 1 12s.43 3.45 1.18 4.93l2.85-2.22.81-.62z" />
          <path fill="#EA4335" d="M12 5.38c1.62 0 3.06.56 4.21 1.64l3.15-3.15C17.45 2.09 14.97 1 12 1 7.7 1 3.99 3.47 2.18 7.07l3.66 2.84c.87-2.6 3.3-4.53 6.16-4.53z" />
        </svg>
        <span v-if="isConnectingCalendar">Connecting your calendar…</span>
        <span v-else-if="signingInWith === 'google'">Continue in your browser…</span>
        <span v-else>Sign in with Google</span>
      </button>

      <button
        :disabled="isSigningIn"
        class="microsoft-btn"
        @click="handleSignIn('microsoft')"
      >
        <svg class="microsoft-icon" viewBox="0 0 21 21" aria-hidden="true">
          <path fill="#F25022" d="M0 0h10v10H0z" />
          <path fill="#7FBA00" d="M11 0h10v10H11z" />
          <path fill="#00A4EF" d="M0 11h10v10H0z" />
          <path fill="#FFB900" d="M11 11h10v10H11z" />
        </svg>
        <span v-if="signingInWith === 'microsoft'">Continue in your browser…</span>
        <span v-else>Sign in with Microsoft</span>
      </button>

      <p v-if="isSigningIn" class="subheading">
        Finish signing in with the browser window we just opened, then come back here.
      </p>

      <p v-if="errorMessage" class="error">{{ errorMessage }}</p>

      <button
        v-if="isSigningIn"
        class="skip-btn cancel-btn"
        @click="handleCancelSignIn"
      >
        Cancel sign-in
      </button>
      <button
        v-else
        class="skip-btn"
        @click="handleSkip"
      >
        Skip for now
      </button>
    </template>
  </div>
</template>

<script setup lang="ts">
import { ref, computed } from 'vue';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { SIGN_IN_CANCELED_ERROR, auth, openSettingsWindow, setOnboarded } from '../tauri';
import { emitNotificationsSync } from '../composables/useMeetingNotifications';
import { ONBOARDING_STEPS, nextStepIndex } from './onboarding';

const currentStep = ref(0);
const step = computed(() => ONBOARDING_STEPS[currentStep.value]);

type SignInProvider = 'google' | 'microsoft';
// The provider whose browser flow is pending. Both buttons disable while
// either is pending; only the clicked one reads "Continue in your browser…".
const signingInWith = ref<SignInProvider | null>(null);
const isSigningIn = computed(() => signingInWith.value !== null);
const isConnectingCalendar = ref(false);
const errorMessage = ref('');

// Persist the "finished onboarding" flag once, at the end of the flow, then
// close this window. Closing is harmless — onboarding is not a background worker.
async function finishOnboarding({ openSettings = false } = {}) {
  await setOnboarded(true);
  if (openSettings) {
    await openSettingsWindow();
  }
  try {
    await getCurrentWindow().close();
  } catch {
    /* window already gone — ignore */
  }
}

// Advance to the next step, or hand the user back to Settings when onboarding
// is done. Skip and successful sign-in should land in the same native UI.
async function advance() {
  const next = nextStepIndex(ONBOARDING_STEPS, currentStep.value);
  if (next === null) {
    try {
      await finishOnboarding({ openSettings: true });
    } catch (error) {
      errorMessage.value =
        error instanceof Error ? error.message : 'Could not finish onboarding';
    }
  } else {
    currentStep.value = next;
  }
}

async function handleSignIn(provider: SignInProvider) {
  signingInWith.value = provider;
  errorMessage.value = '';
  try {
    const result =
      provider === 'google' ? await auth.googleSignIn() : await auth.microsoftSignIn();
    if (result.error) {
      // Treat a user-triggered cancel as silent (matches Settings).
      if (result.error !== SIGN_IN_CANCELED_ERROR) {
        errorMessage.value = result.error;
      }
      return;
    }
    void emitNotificationsSync().catch((err) => {
      console.warn('Failed to sync notifications after sign-in', err);
    });
    // Calendar comes from Google only: ensureCalendarAccess opens Google's
    // Workspace consent page, which a Microsoft user must never land on.
    if (provider === 'google') {
      // Sign-in alone may not carry Calendar: a user who already granted Google
      // Workspace keeps their broader grant, which might not cover Calendar.
      // Non-fatal — onboarding completes either way, and Settings can retry.
      isConnectingCalendar.value = true;
      try {
        await auth.ensureCalendarAccess();
      } catch (err) {
        console.warn('Could not connect Google Calendar during onboarding', err);
      } finally {
        isConnectingCalendar.value = false;
      }
    }
    await finishOnboarding({ openSettings: true });
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : 'Sign in failed';
  } finally {
    signingInWith.value = null;
  }
}

async function handleSkip() {
  if (isSigningIn.value) {
    return;
  }
  await advance();
}

// Abort a pending browser sign-in. The backend resolves the waiting
// sign-in call with the silent-cancel error, which resets the UI.
async function handleCancelSignIn() {
  try {
    await auth.cancelSignIn();
  } catch {
    /* nothing pending — ignore */
  }
}
</script>

<style scoped>
.onboarding {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
  gap: 12px;
  padding: 32px 28px;
  min-height: 100vh;
  box-sizing: border-box;
  font-family: var(--font-system);
  background: var(--bg-onboarding);
}

.logo {
  width: 64px;
  height: 64px;
  object-fit: contain;
  margin-bottom: 4px;
}

.heading {
  font-size: 22px;
  font-weight: 700;
  color: var(--text-body);
  margin: 0;
}

.subheading {
  font-size: 14px;
  color: var(--text-gray);
  margin: 0 0 12px;
  max-width: 320px;
}

.google-btn,
.microsoft-btn {
  width: 100%;
  max-width: 320px;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
  padding: 10px 16px;
  background: var(--bg-surface);
  border: 1px solid var(--border-locate);
  border-radius: 12px;
  box-shadow: var(--shadow-btn-soft);
  font-size: 14px;
  font-weight: 500;
  color: var(--text-slate);
  cursor: pointer;
  transition: background 0.15s;
}

.google-btn:hover,
.microsoft-btn:hover {
  background: var(--bg-hover-cool);
}

.google-btn:disabled,
.microsoft-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.google-icon,
.microsoft-icon {
  width: 20px;
  height: 20px;
  flex-shrink: 0;
}

.error {
  font-size: 12px;
  color: var(--danger-light);
  margin: 0;
}

.skip-btn {
  margin-top: 4px;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-gray);
  background: none;
  border: none;
  cursor: pointer;
}

.skip-btn:hover {
  color: var(--text-body);
  text-decoration: underline;
}

.skip-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
  text-decoration: none;
}

/* macOS theme */
/* Welcome panel: system type scale, push-button sign-in. */
:root[data-theme="macos"] .google-btn,
:root[data-theme="macos"] .microsoft-btn {
  height: 22px;
  box-sizing: border-box;
  padding: 0 12px;
  gap: 8px;
  border: none;
  border-radius: 6px;
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  font-size: 13px;
  font-weight: 400;
  color: var(--text);
  transition: none;
}

:root[data-theme="macos"] .google-btn:hover:not(:disabled),
:root[data-theme="macos"] .microsoft-btn:hover:not(:disabled) {
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  transform: none;
}

:root[data-theme="macos"] .google-btn:active:not(:disabled),
:root[data-theme="macos"] .microsoft-btn:active:not(:disabled) {
  background: var(--bg-active);
}

:root[data-theme="macos"] .google-btn:focus-visible,
:root[data-theme="macos"] .microsoft-btn:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
}

:root[data-theme="macos"] .google-icon,
:root[data-theme="macos"] .microsoft-icon {
  width: 14px;
  height: 14px;
}

:root[data-theme="macos"] .onboarding {
  font-family: var(--font-ui);
}

:root[data-theme="macos"] .logo {
  width: 56px;
  height: 56px;
}

:root[data-theme="macos"] .heading {
  font-size: 17px;
  font-weight: 600;
  color: var(--text);
}

:root[data-theme="macos"] .subheading {
  font-size: 13px;
  color: var(--text-secondary-legible);
}

:root[data-theme="macos"] .error {
  font-size: 11px;
  -webkit-user-select: text;
  user-select: text;
}

:root[data-theme="macos"] .skip-btn {
  font-weight: 400;
  color: var(--text-secondary-legible);
}

:root[data-theme="macos"] .skip-btn:hover {
  color: var(--text-secondary-legible);
  text-decoration: none;
}

:root[data-theme="macos"] .skip-btn:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
  border-radius: 3px;
}
</style>
