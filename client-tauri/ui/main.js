import { $, element, invoke, showError } from './dom.js';
import { openText } from './text.js';

async function connect(address, name, button) {
  showError();
  button.disabled = true;
  try {
    await invoke('connect', { address, name });
    await loadSaved();
    return true;
  } catch (error) {
    showError(error);
    return false;
  } finally {
    button.disabled = false;
  }
}

function hostRow(host, { online, onForget } = {}) {
  const row = document.createElement('li');
  const open = element('button', 'host');
  const dot = element('span', 'dot');
  const detail = [host.os, host.origin].filter(Boolean).join(' · ');
  open.append(dot, element('span', 'name', host.name), element('span', 'detail', detail));
  open.onclick = () => connect(host.origin, host.name, open);
  const text = element('button', 'text', 'Text');
  text.setAttribute('aria-label', `Share text with ${host.name}`);
  text.onclick = () => openText(host.origin, text);
  row.append(open, text);

  const setOnline = (value) => {
    dot.classList.toggle('online', value);
    dot.title = value ? 'Online' : 'Offline';
  };
  if (online !== undefined) setOnline(online);

  if (onForget) {
    const forget = element('button', 'forget', 'Remove');
    forget.setAttribute('aria-label', `Remove ${host.name}`);
    forget.onclick = onForget;
    row.append(forget);
  }
  return { row, setOnline };
}

async function loadSaved() {
  const note = $('saved-note');
  try {
    const hosts = await invoke('saved_hosts');
    const rows = hosts.map((host) =>
      hostRow(host, {
        onForget: async () => {
          try {
            await invoke('forget_host', { origin: host.origin });
          } catch (error) {
            showError(error);
          }
          await loadSaved();
        },
      }),
    );
    $('saved').replaceChildren(...rows.map(({ row }) => row));
    note.textContent = hosts.length ? '' : 'Computers you connect to appear here.';

    const online = await invoke('check_hosts', { origins: hosts.map((host) => host.origin) });
    rows.forEach(({ setOnline }, index) => setOnline(online[index]));
  } catch (error) {
    note.textContent = String(error);
  }
}

async function discover(command, id, { empty, missing }) {
  const note = $(`${id}-note`);
  note.textContent = 'Searching…';
  $(id).replaceChildren();
  try {
    const hosts = await invoke(command);
    $(id).replaceChildren(...(hosts ?? []).map((host) => hostRow(host, { online: true }).row));
    note.textContent = !hosts ? missing : hosts.length ? '' : empty;
  } catch (error) {
    note.textContent = String(error);
  }
}

async function refresh() {
  $('refresh').disabled = true;
  await Promise.all([
    loadSaved(),
    discover('discover_lan', 'lan', { empty: 'No computers found. Direct Network must be on in TailRemote.' }),
    discover('discover_tailnet', 'tailnet', {
      empty: 'No computers with TailRemote are online.',
      missing: 'Tailscale is not installed on this device.',
    }),
  ]);
  $('refresh').disabled = false;
}

$('connect').onsubmit = async (event) => {
  event.preventDefault();
  const button = event.submitter ?? $('connect').querySelector('button');
  if (await connect($('address').value, '', button)) $('address').value = '';
};
$('refresh').onclick = refresh;
refresh();
