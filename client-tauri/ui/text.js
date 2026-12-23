import { $, element, invoke, showError } from './dom.js';

let peers = [];
let openPeer = null;
const unread = new Set();

/** Opens the text shared with the computer at `address`, pairing first if needed. */
export async function openText(address, button) {
  showError();
  button.disabled = true;
  try {
    const result = await invoke('text_open', { address });
    if (result.status === 'connected') {
      await show(result.peer);
    } else {
      $('pairing-to').textContent = result.name;
      $('code').value = '';
      $('pairing').showModal();
    }
  } catch (error) {
    showError(error);
  } finally {
    button.disabled = false;
  }
}

async function show(peer) {
  openPeer = peer;
  unread.delete(peer);
  $('entries').replaceChildren();
  $('text-input').value = '';
  showError(null, 'text-error');
  $('hosts-view').hidden = true;
  $('text-view').hidden = false;
  await loadPeers();
  await loadEntries();
  $('text-input').focus();
}

function back() {
  openPeer = null;
  $('text-view').hidden = true;
  $('hosts-view').hidden = false;
}

async function loadServer() {
  try {
    const on = await invoke('text_server');
    $('text-server').checked = on;
    $('text-server-state').textContent = on ? 'On' : 'Off';
  } catch (error) {
    $('text-server').checked = false;
    $('text-server-state').textContent = 'Off';
    $('peers-note').textContent = String(error);
  }
}

$('text-server').onchange = async (event) => {
  const on = event.target.checked;
  event.target.disabled = true;
  try {
    const now = await invoke('text_set_server', { enabled: on });
    event.target.checked = now;
    $('text-server-state').textContent = now ? 'On' : 'Off';
    await loadPeers();
  } catch (error) {
    event.target.checked = !on;
    showError(error);
  } finally {
    event.target.disabled = false;
  }
};

async function loadPeers() {
  try {
    peers = await invoke('text_peers');
    $('peers').replaceChildren(...peers.map(peerRow));
    $('peers-note').textContent = peers.length
      ? ''
      : 'Choose Text next to a computer. TailRemote Client has to be running there too.';
  } catch (error) {
    $('peers-note').textContent = String(error);
  }
  const current = peers.find(({ id }) => id === openPeer);
  if (openPeer && !current) back();
  if (current) {
    $('text-name').textContent = current.name;
    $('text-state').textContent = current.online
      ? 'Connected'
      : 'Offline. Text you share now is delivered when both apps are running.';
  }
}

function peerRow({ id, name, online }) {
  const row = document.createElement('li');
  const open = element('button', 'host');
  const dot = element('span', online ? 'dot online' : 'dot');
  const state = online ? 'Connected' : 'Offline';
  open.append(dot, element('span', 'name', name), element('span', 'detail', unread.has(id) ? 'New text' : state));
  open.onclick = () => show(id);

  const forget = element('button', 'forget', 'Remove');
  forget.setAttribute('aria-label', `Remove ${name} from shared text`);
  forget.onclick = async () => {
    try {
      await invoke('text_forget', { peer: id });
    } catch (error) {
      showError(error);
    }
    await loadPeers();
  };
  row.append(open, forget);
  return row;
}

async function loadEntries() {
  const peer = openPeer;
  if (!peer) return;
  try {
    const entries = await invoke('text_history', { peer });
    if (peer !== openPeer) return;
    $('entries').replaceChildren(...entries.map(entryRow));
    $('entries').scrollTop = $('entries').scrollHeight;
  } catch (error) {
    showError(error, 'text-error');
  }
}

function entryRow({ mine, text, delivered }) {
  const row = element('li', mine ? 'entry mine' : 'entry');
  const name = peers.find(({ id }) => id === openPeer)?.name ?? '';
  const from = mine ? (delivered ? 'You' : 'You, not delivered yet') : name;
  const copy = element('button', 'copy', 'Copy');
  copy.onclick = async () => {
    try {
      await navigator.clipboard.writeText(text);
      copy.textContent = 'Copied';
      setTimeout(() => (copy.textContent = 'Copy'), 1500);
    } catch (error) {
      showError(`Could not copy: ${error.message}`, 'text-error');
    }
  };
  const head = element('div', 'entry-head');
  head.append(element('span', 'detail', from), copy);
  row.append(head, element('pre', '', text));
  return row;
}

$('address-text').onclick = () => openText($('address').value, $('address-text'));
$('text-back').onclick = back;

$('text-form').onsubmit = async (event) => {
  event.preventDefault();
  showError(null, 'text-error');
  try {
    await invoke('text_send', { peer: openPeer, content: $('text-input').value });
    $('text-input').value = '';
    await loadEntries();
  } catch (error) {
    showError(error, 'text-error');
  }
  $('text-input').focus();
};
$('text-input').onkeydown = (event) => {
  if (event.key !== 'Enter' || event.shiftKey || event.isComposing) return;
  event.preventDefault();
  $('text-form').requestSubmit();
};

$('pairing-form').onsubmit = async (event) => {
  event.preventDefault();
  const button = $('pairing-form').querySelector('.primary');
  button.disabled = true;
  try {
    const peer = await invoke('text_pair', { code: $('code').value });
    $('pairing').close();
    await show(peer);
  } catch (error) {
    $('pairing').close();
    showError(error);
  } finally {
    button.disabled = false;
  }
};
$('pairing-cancel').onclick = () => $('pairing').close();
// Also covers Esc. After pairing there is nothing left to cancel.
$('pairing').onclose = () => invoke('text_cancel_pairing').catch(showError);
$('pairing-reject').onclick = () => invoke('text_cancel_pairing').catch(showError);

const handlers = {
  peers: loadPeers,
  delivered: ({ peer }) => peer === openPeer && loadEntries(),
  received: async ({ peer }) => {
    if (peer === openPeer) return loadEntries();
    // Show the text right away unless the user is busy with another computer.
    if (!openPeer && !$('pairing').open) return show(peer);
    unread.add(peer);
    await loadPeers();
  },
  pairing_request: ({ name, code }) => {
    $('pairing-from').textContent = name;
    $('pairing-code').textContent = `${code.slice(0, 3)} ${code.slice(3)}`;
    $('pairing-request').hidden = false;
  },
  pairing_closed: () => {
    $('pairing-request').hidden = true;
  },
};
await window.__TAURI__.event.listen('text', ({ payload }) => handlers[payload.type]?.(payload));
await loadServer();
await loadPeers();
