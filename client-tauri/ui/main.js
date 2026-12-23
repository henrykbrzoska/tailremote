import { $, element, invoke, showError } from './dom.js';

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

async function copyHostLink(host, button) {
  try {
    const link = host.shareLink || (await invoke('host_link', { address: host.origin }));
    await navigator.clipboard.writeText(link);
    const label = button.textContent;
    button.textContent = 'Copied';
    setTimeout(() => (button.textContent = label), 1500);
  } catch (error) {
    showError(`Could not copy link: ${error.message}`);
  }
}

let linkHost = null;

async function showHostLink(host, button) {
  showError();
  button.disabled = true;
  try {
    const link = host.shareLink || (await invoke('host_link', { address: host.origin }));
    const svg = await invoke('host_qr', { link });
    linkHost = { ...host, origin: link };
    $('host-link-name').textContent = host.name;
    $('host-link-url').textContent = link;
    // SVG comes from our own QR encoder over a validated origin.
    $('host-link-qr').innerHTML = svg;
    $('host-link').showModal();
  } catch (error) {
    showError(error);
  } finally {
    button.disabled = false;
  }
}

$('host-link-copy').onclick = () => linkHost && copyHostLink(linkHost, $('host-link-copy'));
$('host-link-close').onclick = () => $('host-link').close();

function hostRow(host, { online, onForget } = {}) {
  const row = document.createElement('li');
  const open = element('button', 'host');
  const dot = element('span', 'dot');
  const detail = [host.os, host.origin].filter(Boolean).join(' · ');
  open.append(dot, element('span', 'name', host.name), element('span', 'detail', detail));
  open.onclick = () => connect(host.origin, host.name, open);
  const qr = element('button', 'qr', 'QR');
  qr.setAttribute('aria-label', `Show QR code for ${host.name}`);
  qr.onclick = () => showHostLink(host, qr);
  const copy = element('button', 'copy-link', 'Copy link');
  copy.setAttribute('aria-label', `Copy link to ${host.name}`);
  copy.onclick = () => copyHostLink(host, copy);
  row.append(open, qr, copy);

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

async function loadThisComputer() {
  try {
    const hosts = await invoke('this_computer');
    $('this-section').hidden = !hosts?.length;
    if (!hosts?.length) return;
    $('this').replaceChildren(...hosts.map((host) => hostRow(host, { online: true }).row));
  } catch (error) {
    $('this-note').textContent = String(error);
  }
}

async function refresh() {
  $('refresh').disabled = true;
  await Promise.all([
    loadThisComputer(),
    loadSaved(),
    discover('discover_lan', 'lan', { empty: 'No computers found. Direct Network must be on in TailRemote.' }),
    discover('discover_tailnet', 'tailnet', {
      empty: 'No computers with TailRemote are online.',
      missing: /Android/.test(navigator.userAgent)
        ? 'Android apps cannot list the tailnet. Turn Tailscale on and enter the computer’s full name above.'
        : 'Tailscale is not installed on this device.',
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
