// The apis of the core, called by their names (doc/fsch_impl.md#the-apis), and what the page asks of
// the window it is in (shell/*: files opened, shown, copied, dragged out; a folder chosen).
//
// In the window (Tauri) an api goes through one command of the window, api_call. In a browser (the
// page developed, or looked at by a test) it goes over http to `fsch serve`
// (?backend=http://127.0.0.1:45440), and what only the window does is said not to be there.
const tauri = typeof window !== 'undefined' && window.__TAURI_INTERNALS__ ? window.__TAURI_INTERNALS__ : null;
export const isWindow = Boolean(tauri);
const backend = new URLSearchParams(typeof window !== 'undefined' ? window.location.search : '').get('backend') ?? 'http://127.0.0.1:45440';

// what an api refused: its message, and the code of the refusal
export class ApiError extends Error {
  constructor(message, code) {
    super(message);
    this.code = code;
  }
}

function answerData(name, answer) {
  if (!answer || answer.code !== 0) throw new ApiError(answer?.message || `the api ${name} refused`, answer?.code ?? -5);
  return answer.data;
}

export async function call(name, param = {}) {
  if (tauri) return answerData(name, await tauri.invoke('api_call', { name, param }));
  // a page in a browser: what the window does itself is not there (a test stands one in: window.fschShell)
  if (name.startsWith('shell/')) {
    const standIn = typeof window !== 'undefined' ? window.fschShell : null;
    if (standIn) return standIn(name, param);
    throw new ApiError('Only the window of the app does this.', -4);
  }
  const response = await fetch(`${backend}/api`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ name, param }) });
  return answerData(name, await response.json());
}

// a text put on the system's clipboard
export async function textCopy(text) {
  if (tauri) {
    const said = await call('shell/copyText', { text });
    if (said?.isCopied) return;
  }
  await navigator.clipboard.writeText(text);
}

// a folder chosen through the system's dialog (in a browser: typed)
export async function folderPick({ title } = {}) {
  if (!tauri) {
    const typed = window.prompt(title ?? 'Folder', '');
    return typed && typed.trim() ? typed.trim() : null;
  }
  const { open } = await import('@tauri-apps/plugin-dialog');
  const picked = await open({ title, multiple: false, directory: true, recursive: false });
  return typeof picked === 'string' ? picked : null;
}

export async function windowTitleSet(title) {
  if (!tauri) {
    document.title = title;
    return;
  }
  const { getCurrentWindow } = await import('@tauri-apps/api/window');
  await getCurrentWindow().setTitle(title);
}

// a press on the frame of the window (its title bar), which the page never sees: told by the window
export async function framePressListen(onPress) {
  if (!tauri) return () => {};
  const { listen } = await import('@tauri-apps/api/event');
  return listen('window-frame-press', () => onPress());
}
