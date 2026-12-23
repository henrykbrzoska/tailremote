export const { invoke } = window.__TAURI__.core;
export const $ = (id) => document.getElementById(id);

export function showError(error, id = 'error') {
  $(id).textContent = error ? String(error) : '';
  $(id).hidden = !error;
}

// Names and texts come from the network, so they are only ever set as text.
export function element(tag, className, text = '') {
  const node = document.createElement(tag);
  node.className = className;
  node.textContent = text;
  return node;
}
