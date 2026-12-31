import { computed, getCurrentScope, onScopeDispose, ref } from 'vue';
import { api, workspace, WORKSPACE_SWITCH_BUSY } from '../tauri';

export interface Workspace {
  id: string;
  name: string;
  /** The user's membership in it, which the switch endpoint asks for. */
  mappingId: string;
  isCurrent: boolean;
}

interface RawWorkspace {
  id?: unknown;
  name?: unknown;
  orgUserMappingId?: unknown;
  isActive?: unknown;
  isGuest?: unknown;
  canAccessOrganization?: unknown;
  hasBaseLicense?: unknown;
}

function parseWorkspace(raw: RawWorkspace): Workspace | null {
  const { id, name, orgUserMappingId: mapping } = raw;
  if (typeof id !== 'string' || !id || typeof name !== 'string' || !name) return null;
  if (typeof mapping !== 'string' && typeof mapping !== 'number') return null;
  const isCurrent = raw.isActive === true;
  // The web app's rule: a guest needs access and a base license to switch in.
  const enterable =
    !raw.isGuest || (raw.canAccessOrganization !== false && raw.hasBaseLicense === true);
  if (!enterable && !isCurrent) return null;
  return { id, name, mappingId: String(mapping), isCurrent };
}

/** The signed-in user's workspaces. Hits the network: never call it on Local. */
export async function fetchWorkspaces(): Promise<Workspace[]> {
  const res = await api.request('GET', '/users/organizations');
  const list = (res.data as { organizations?: unknown } | null)?.organizations;
  if (res.status !== 200 || !Array.isArray(list)) {
    throw new Error(`Failed to load workspaces (${res.status})`);
  }
  return (list as RawWorkspace[]).map(parseWorkspace).filter((w): w is Workspace => w !== null);
}

/** The session's workspace id. Asks the server only when it isn't stored yet
 *  (just after a sign-in); rejects when it can't be known. */
export async function currentWorkspaceId(): Promise<string> {
  const stored = await workspace.currentId();
  if (stored) return stored;
  const res = await api.request('GET', '/auth/me');
  const id = (res.data as { org_id?: unknown } | null)?.org_id;
  if (res.status !== 200 || (typeof id !== 'string' && typeof id !== 'number') || id === '') {
    throw new Error(`Could not read the current workspace (${res.status})`);
  }
  return String(id);
}

/** The workspaces the user can record into, and switching between them. */
export function useWorkspaces() {
  const workspaces = ref<Workspace[]>([]);
  const status = ref<'loading' | 'ready' | 'error'>('loading');
  const switching = ref(false);
  const switchError = ref('');
  const current = computed(() => workspaces.value.find((w) => w.isCurrent) ?? null);

  // Bumped by every refresh and switch, so an overtaken response is discarded.
  let requestId = 0;
  // Its owner unmounted (e.g. the user picked Local): ask the network no more.
  let disposed = false;
  if (getCurrentScope()) onScopeDispose(() => (disposed = true));

  /** Re-read the list. Never throws: a failure sets `status` and shows no list
   *  rather than one that may be stale. */
  async function refresh(): Promise<void> {
    const mine = ++requestId;
    try {
      const next = await fetchWorkspaces();
      if (mine !== requestId) return;
      workspaces.value = next;
      status.value = 'ready';
    } catch (e) {
      console.warn('Failed to load workspaces', e);
      if (mine !== requestId) return;
      workspaces.value = [];
      status.value = 'error';
    }
  }

  async function switchTo(id: string): Promise<void> {
    const target = workspaces.value.find((w) => w.id === id);
    if (!target || target.isCurrent || switching.value) return;
    switching.value = true;
    switchError.value = '';
    try {
      await workspace.switchTo(target.id, target.mappingId);
      requestId += 1;
      workspaces.value = workspaces.value.map((w) => ({ ...w, isCurrent: w.id === target.id }));
    } catch (e) {
      console.warn('Failed to switch workspace', e);
      switchError.value =
        e === WORKSPACE_SWITCH_BUSY
          ? 'Finish the current recording or upload before switching.'
          : `Couldn't switch to ${target.name}. Try again.`;
    } finally {
      switching.value = false;
    }
    // The server has the last word, whichever way the switch went.
    if (!disposed) await refresh();
  }

  return { workspaces, status, current, switching, switchError, refresh, switchTo };
}
