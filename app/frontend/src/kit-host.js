// What the components of the Material UI kit (react-comp-misc mui/, @react-comp-misc/mui/README.md#the-host)
// take from this app: its words, its store, what it remembers (the widths of the columns), a folder
// chosen in its window. Imported first by main.jsx, before anything is drawn.
import { hostSet } from '@wwf971/react-comp-misc/mui/host.js';
import { folderPick } from './api.js';
import { t } from './i18n.js';
import { store } from './store.js';

const UI_STATE_KEY = 'fsch.uiState';
const uiStateRead = () => {
  try {
    return JSON.parse(localStorage.getItem(UI_STATE_KEY) ?? '{}') ?? {};
  } catch {
    return {};
  }
};

hostSet({
  t,
  store: { busy: store.busy, go: () => {}, graph: { get: () => null }, dialogOpen: () => {}, noticeSet: (tone, text) => store.noticeSet(tone, text) },
  uiState: {
    get: (key) => uiStateRead()[key],
    set: (key, value) => {
      const held = uiStateRead();
      held[key] = value;
      localStorage.setItem(UI_STATE_KEY, JSON.stringify(held));
    },
    defaultOf: () => undefined,
  },
  folderPick: () => folderPick({ title: t('Choose a folder') }),
});
