import { describe, it, expect, vi, beforeEach } from 'vitest';

const request = vi.fn();
const switchTo = vi.fn();
const currentId = vi.fn();
vi.mock('../tauri', () => ({
  WORKSPACE_SWITCH_BUSY: 'workspace-switch-busy',
  api: { request: (...a: unknown[]) => request(...a) },
  workspace: { switchTo: (...a: unknown[]) => switchTo(...a), currentId: () => currentId() },
}));

import { currentWorkspaceId, useWorkspaces } from './useWorkspaces';

const acme = { id: 'org-a', name: 'Acme', orgUserMappingId: '11', isActive: true };
const beta = { id: 'org-b', name: 'Beta', orgUserMappingId: 12, isActive: false };
const reply = (organizations: unknown, status = 200) => ({ status, data: { organizations } });

beforeEach(() => {
  vi.resetAllMocks();
  vi.spyOn(console, 'warn').mockImplementation(() => {});
});

describe('currentWorkspaceId', () => {
  it('uses the stored id without a request', async () => {
    currentId.mockResolvedValue('org-a');
    await expect(currentWorkspaceId()).resolves.toBe('org-a');
    expect(request).not.toHaveBeenCalled();
  });

  it('asks the server when none is stored yet', async () => {
    currentId.mockResolvedValue(null);
    request.mockResolvedValue({ status: 200, data: { org_id: 'org-b' } });
    await expect(currentWorkspaceId()).resolves.toBe('org-b');
    expect(request).toHaveBeenCalledWith('GET', '/auth/me');
  });

  it('rejects when it cannot be known', async () => {
    currentId.mockResolvedValue(null);
    request.mockResolvedValue({ status: 500, data: null });
    await expect(currentWorkspaceId()).rejects.toThrow();
  });
});

describe('useWorkspaces refresh', () => {
  it('lists the workspaces and marks the current one', async () => {
    request.mockResolvedValue(reply([acme, beta]));
    const ws = useWorkspaces();
    await ws.refresh();
    expect(request).toHaveBeenCalledWith('GET', '/users/organizations');
    expect(ws.status.value).toBe('ready');
    expect(ws.workspaces.value.map((w) => w.name)).toEqual(['Acme', 'Beta']);
    expect(ws.current.value?.id).toBe('org-a');
  });

  it('leaves out guest workspaces the account cannot enter', async () => {
    request.mockResolvedValue(
      reply([
        acme,
        { ...beta, isGuest: true, canAccessOrganization: false, hasBaseLicense: true },
        { ...beta, id: 'org-c', isGuest: true, canAccessOrganization: true, hasBaseLicense: false },
        { ...beta, id: 'org-d', isGuest: true, canAccessOrganization: true, hasBaseLicense: true },
      ])
    );
    const ws = useWorkspaces();
    await ws.refresh();
    expect(ws.workspaces.value.map((w) => w.id)).toEqual(['org-a', 'org-d']);
  });

  it.each([
    ['an error status', () => Promise.resolve({ status: 500, data: null })],
    ['a malformed body', () => Promise.resolve({ status: 200, data: {} })],
    ['a network failure', () => Promise.reject(new Error('offline'))],
  ])('reads %s as an error and keeps no stale list', async (_name, fail) => {
    request.mockResolvedValueOnce(reply([acme, beta]));
    const ws = useWorkspaces();
    await ws.refresh();
    request.mockImplementationOnce(fail);
    await ws.refresh();
    expect(ws.status.value).toBe('error');
    expect(ws.workspaces.value).toEqual([]);
  });

  it('ignores a slow response that a newer refresh overtook', async () => {
    let finishSlow!: (v: unknown) => void;
    request.mockReturnValueOnce(new Promise((r) => (finishSlow = r)));
    request.mockResolvedValueOnce(
      reply([{ ...acme, isActive: false }, { ...beta, isActive: true }])
    );
    const ws = useWorkspaces();
    const slow = ws.refresh();
    await ws.refresh();
    finishSlow(reply([acme, beta]));
    await slow;
    expect(ws.current.value?.id).toBe('org-b');
  });
});

describe('useWorkspaces switchTo', () => {
  async function ready() {
    request.mockResolvedValue(reply([acme, beta]));
    const ws = useWorkspaces();
    await ws.refresh();
    return ws;
  }

  it('switches and shows the new workspace', async () => {
    const ws = await ready();
    switchTo.mockResolvedValue(undefined);
    request.mockResolvedValue(reply([{ ...acme, isActive: false }, { ...beta, isActive: true }]));
    await ws.switchTo('org-b');
    expect(switchTo).toHaveBeenCalledWith('org-b', '12');
    expect(ws.current.value?.id).toBe('org-b');
    expect(ws.switching.value).toBe(false);
    expect(ws.switchError.value).toBe('');
  });

  it('keeps the old workspace when the switch fails', async () => {
    const ws = await ready();
    switchTo.mockRejectedValue('API returned 403');
    await ws.switchTo('org-b');
    expect(ws.current.value?.id).toBe('org-a');
    expect(ws.switchError.value).toBe("Couldn't switch to Beta. Try again.");
  });

  it('says why when a recording or upload is in the way', async () => {
    const ws = await ready();
    switchTo.mockRejectedValue('workspace-switch-busy');
    await ws.switchTo('org-b');
    expect(ws.switchError.value).toBe('Finish the current recording or upload before switching.');
  });

  it('does nothing for the current or an unknown workspace', async () => {
    const ws = await ready();
    await ws.switchTo('org-a');
    await ws.switchTo('nope');
    expect(switchTo).not.toHaveBeenCalled();
  });
});
