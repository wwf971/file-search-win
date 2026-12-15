// The window (doc/fsch_impl_ui.md#the-window): from the top, the menu bar, the search (its words and how
// they are read), the conditions when they are open, the bookmark bar (the bookmarks, then the recent
// queries), the results, the status bar. Every line is a general component of the Material UI kit
// (MenuBar, SearchField, LogicEditor, BookmarkBar, VirtualTable, StatusBar, PointMenu); this file says
// what they hold.
import { useEffect } from 'react';
import { observer } from 'mobx-react-lite';
import Alert from '@mui/material/Alert';
import Box from '@mui/material/Box';
import Divider from '@mui/material/Divider';
import Snackbar from '@mui/material/Snackbar';
import { LanguageButton } from '@wwf971/react-comp-misc/mui/LanguageButton.jsx';
import { MenuBar, menuAllClose, PointMenu } from '@wwf971/react-comp-misc/mui/MenuBar.jsx';
import { language, LANGUAGE_LIST, t } from '../i18n.js';
import { framePressListen, windowTitleSet } from '../api.js';
import { configSet, start, store } from '../store.js';
import { menuListOf, keyHandle } from '../command.js';
import { BookmarkDialog, ConfirmDialog } from './BookmarkDialog.jsx';
import { BookmarkManager } from './BookmarkManager.jsx';
import { BookmarkRow } from './BookmarkRow.jsx';
import { QueryPanel } from './QueryPanel.jsx';
import { ResultTable } from './ResultTable.jsx';
import { SearchBar } from './SearchBar.jsx';
import { SettingsDialog } from './SettingsDialog.jsx';
import { StatusLine } from './StatusLine.jsx';
import { SyntaxDialog } from './SyntaxDialog.jsx';

export const App = observer(function App() {
  useEffect(() => {
    start();
    const listener = (event) => keyHandle(event);
    window.addEventListener('keydown', listener);
    // a press on the title bar closes the menu open, as a press anywhere in the page does
    const unlisten = framePressListen(menuAllClose);
    return () => {
      window.removeEventListener('keydown', listener);
      unlisten.then((stop) => stop());
    };
  }, []);
  // the window says what is searched: the words typed, or the bookmark taken
  const title = store.query.text.trim() ? `${store.query.text.trim()} - ${t('File Search')}` : t('File Search');
  useEffect(() => { windowTitleSet(title); }, [title]);
  const dialog = store.dialog;
  return (
    <Box sx={{ height: '100vh', display: 'flex', flexDirection: 'column', bgcolor: 'background.default', color: 'text.primary', minWidth: 0 }}>
      <Box sx={{ bgcolor: 'background.paper', borderBottom: 1, borderColor: 'divider', flex: 'none' }}>
        <MenuBar label={t('Menu')} menuList={menuListOf()}
          end={<LanguageButton languageList={LANGUAGE_LIST.filter((one) => one.id !== 'auto').map((one) => ({ code: one.id, label: one.label, short: one.short }))} code={language.id} onChoose={(code) => configSet('app.language', code)} />} />
      </Box>
      <Box sx={{ bgcolor: 'background.paper', flex: 'none' }}>
        <SearchBar />
        <QueryPanel />
        <Divider />
        <BookmarkRow />
      </Box>
      <Divider />
      <ResultTable />
      <StatusLine />
      {store.menu ? <PointMenu at={store.menu.at} itemList={store.menu.itemList} onClose={() => { store.menu = null; }} label={store.menu.label} /> : null}
      {dialog?.kind === 'settings' ? <SettingsDialog tab={dialog.tab} /> : null}
      {dialog?.kind === 'bookmark' ? <BookmarkDialog id={dialog.id} tab={dialog.tab} /> : null}
      {dialog?.kind === 'bookmarkManage' ? <BookmarkManager /> : null}
      {dialog?.kind === 'syntax' ? <SyntaxDialog /> : null}
      {dialog?.kind === 'confirm' ? <ConfirmDialog dialog={dialog} /> : null}
      <Snackbar key={store.notice?.at} open={Boolean(store.notice)} autoHideDuration={store.notice?.tone === 'error' ? 8000 : 3500} onClose={(event, reason) => { if (reason !== 'clickaway') store.notice = null; }}
        anchorOrigin={{ vertical: 'bottom', horizontal: 'center' }} sx={{ bottom: '36px !important' }}>
        <Alert severity={store.notice?.tone ?? 'info'} variant="filled" onClose={() => { store.notice = null; }} sx={{ maxWidth: 640, wordBreak: 'break-word', alignItems: 'center' }}>{store.notice?.text}</Alert>
      </Snackbar>
    </Box>
  );
});
