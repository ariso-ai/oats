// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';

const request = vi.fn();
const switchTo = vi.fn();
vi.mock('../tauri', () => ({
  WORKSPACE_SWITCH_BUSY: 'workspace-switch-busy',
  api: { request: (...a: unknown[]) => request(...a) },
  workspace: { switchTo: (...a: unknown[]) => switchTo(...a) },
}));

import WorkspaceSetting from './WorkspaceSetting.vue';

const acme = { id: 'org-a', name: 'Acme', orgUserMappingId: '11', isActive: true };
const beta = { id: 'org-b', name: 'Beta', orgUserMappingId: '12', isActive: false };
const reply = (organizations: unknown[]) => ({ status: 200, data: { organizations } });

async function mountWith(organizations: unknown[], disabled = false) {
  request.mockResolvedValue(reply(organizations));
  const wrapper = mount(WorkspaceSetting, { props: { disabled } });
  await flushPromises();
  return wrapper;
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.spyOn(console, 'warn').mockImplementation(() => {});
});

describe('WorkspaceSetting', () => {
  it('shows a single workspace as plain text', async () => {
    const wrapper = await mountWith([acme]);
    expect(wrapper.text()).toContain('Acme');
    expect(wrapper.find('select').exists()).toBe(false);
  });

  it('offers every workspace with the current one selected', async () => {
    const wrapper = await mountWith([acme, beta]);
    const select = wrapper.get('select');
    expect(select.findAll('option').map((o) => o.text())).toEqual(['Acme', 'Beta']);
    expect((select.element as HTMLSelectElement).value).toBe('org-a');
  });

  it('puts the menu back on the old workspace when a switch fails', async () => {
    const wrapper = await mountWith([acme, beta]);
    switchTo.mockRejectedValue('API returned 500');
    await wrapper.get('select').setValue('org-b');
    await flushPromises();
    expect((wrapper.get('select').element as HTMLSelectElement).value).toBe('org-a');
    expect(wrapper.get('[role="alert"]').text()).toContain("Couldn't switch to Beta");
  });

  it('is disabled while recording, and says why', async () => {
    const wrapper = await mountWith([acme, beta], true);
    expect(wrapper.get('select').attributes('disabled')).toBeDefined();
    expect(wrapper.text()).toContain("Workspace can't be changed while recording.");
  });

  it('says when there are no workspaces', async () => {
    const wrapper = await mountWith([]);
    expect(wrapper.text()).toContain('No workspaces available');
  });

  it('offers a retry when the list cannot be loaded', async () => {
    request.mockRejectedValueOnce(new Error('offline'));
    const wrapper = mount(WorkspaceSetting, { props: { disabled: false } });
    await flushPromises();
    expect(wrapper.text()).toContain("Couldn't load workspaces");
    request.mockResolvedValue(reply([acme]));
    await wrapper.get('button').trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('Acme');
  });
});
