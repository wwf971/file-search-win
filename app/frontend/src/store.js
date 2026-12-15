// What the page holds and does (doc/fsch_impl_ui.md#the-store): the query being typed and how it is
// read, the search it made and the rows read of it, what is selected, the bookmarks and the recent
// queries, the settings and the locations. Every view draws from here and asks here; nothing of a
// view calls the core itself.
import { observable, runInAction, toJS } from 'mobx';
import { rankMove, rankSort } from '@wwf971/react-comp-misc/mui/rank.js';
import { rangeListCount, selectionEmpty } from '@wwf971/react-comp-misc/mui/virtual-table-data.js';
import { call, isWindow, textCopy } from './api.js';
import { languageSet, t } from './i18n.js';

export const queryEmpty = () => ({ text: '', target: 'name', kind: 'all', isRegex: false, isCase: false, expr: null });

// a query as kept (a bookmark's, a recent one's), with what it lacks filled in
export const queryOf = (said) => ({ ...queryEmpty(), ...(said ?? {}), expr: said?.expr ?? null });

const exprIsEmpty = (expr) => !expr || (typeof expr === 'object' && (expr.itemList ?? null) !== null && !expr.itemList.length && ['and', 'or', 'not'].includes(expr.op));

// what makes two queries the same one (the core's query_key: the words without the spaces at their ends,
// / and \ alike unless they are regular expressions)
export function queryKey(said) {
  const query = queryOf(said);
  return JSON.stringify({
    text: query.isRegex ? query.text.trim() : query.text.trim().replace(/\\/g, '/'), target: query.target || 'name', kind: query.kind || 'all', isRegex: Boolean(query.isRegex), isCase: Boolean(query.isCase),
    expr: exprIsEmpty(query.expr) ? null : query.expr,
  });
}

export const store = observable({
  busy: {},
  info: null,
  config: { valueByKey: {}, declList: [] },
  status: { generation: 0, itemCount: 0, locationList: [], ntfs: {} },
  isStarted: false,
  query: queryEmpty(),
  sort: { by: 'name', isDesc: false },
  search: { id: 0, total: 0, ms: 0, generation: 0, problem: '', isBusy: false, key: '' },
  rowByAt: observable.map(new Map(), { deep: false }),
  // rows read so far: changes when rows come in (the table is drawn again)
  rowVersion: 0,
  selection: selectionEmpty(),
  scrollKey: 0,
  bookmarkList: [],
  recentList: [],
  // the bookmark whose query was taken: its newest version, compared with the query as it is now
  bookmarkActiveId: null,
  isAdvancedOpen: false,
  dialog: null,
  notice: null,
  menu: null,
  settingOf(key) {
    return this.config.valueByKey[key];
  },
  noticeSet(tone, text) {
    this.notice = { tone, text, at: Date.now() };
  },
}, { rowByAt: false }, { deep: true });

// ---- the start ----

export async function start() {
  try {
    const [info, config] = await Promise.all([call('app/info'), call('config/get')]);
    runInAction(() => {
      store.info = info;
      store.config = config;
    });
    languageSet(config.valueByKey['app.language']);
  } catch (error) {
    store.noticeSet('error', t('The core does not answer: {message}', { message: error.message }));
    return;
  }
  await Promise.all([statusRead(), bookmarkRead(), recentRead()]);
  store.isStarted = true;
  searchRun();
  setInterval(statusTick, 1000);
}

// ---- the index: its locations and what they are doing ----

export async function statusRead() {
  try {
    const status = await call('index/status');
    runInAction(() => { store.status = status; });
  } catch {
    // the next tick tries again
  }
}

// when the search was last made again because the index changed
let refreshLast = 0;

async function statusTick() {
  await statusRead();
  // the index changed since the search was made: made again, what was selected kept. Not more often
  // than every 2 s, nor more than a twentieth of the time (a search of millions takes a moment): a
  // drive whose files change all the time (a program's caches) never keeps the machine busy
  const isLive = store.settingOf('search.isLive') !== false;
  const gap = Math.max(2000, (store.search.ms ?? 0) * 20);
  if (!isLive || store.search.isBusy || !store.search.id || store.status.generation === store.search.generation || Date.now() - refreshLast < gap) return;
  refreshLast = Date.now();
  searchRun({ isRefresh: true });
}

export const locationList = () => store.status.locationList ?? [];

export async function configSet(key, value) {
  try {
    const config = await call('config/set', { key, value });
    runInAction(() => { store.config = config; });
    if (key === 'app.language') languageSet(value);
    if (key === 'result.isFolderFirst') searchRun({ isRefresh: true });
    if (key === 'recent.max') recentRead();
    if (key === 'api.isOn') apiInfoRead();
  } catch (error) {
    store.noticeSet('error', error.message);
  }
}

// ---- the search ----

let searchTimer = null;
let searchSeq = 0;
const ROW_BLOCK = 100;
const blockDoneSet = new Set();

// the query changed: searched again a moment later (the next letter typed may come first)
export function searchSoon(delay = 90) {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => searchRun(), delay);
}

export function queryChange(patch) {
  Object.assign(store.query, patch);
  // everything cleared: a new query begins, no longer the bookmark's
  if (!store.query.text.trim() && exprIsEmpty(store.query.expr)) store.bookmarkActiveId = null;
  searchSoon();
}

export async function searchRun({ isRefresh = false } = {}) {
  clearTimeout(searchTimer);
  const seq = ++searchSeq;
  const query = toJS(store.query);
  const key = queryKey(query);
  // what is selected, by the keys of its rows, to be found again in the new search
  const keepList = isRefresh ? selectedKeyList() : [];
  const focusKey = isRefresh ? rowFreshAt(store.selection.focus)?.key : null;
  store.search.isBusy = true;
  try {
    const said = await call('search/run', { query, sort: toJS(store.sort) });
    if (seq !== searchSeq) return;
    let atList = [];
    let focusAt = -1;
    if (keepList.length || focusKey) {
      const located = await call('search/locate', { searchId: said.searchId, keyList: [...keepList, ...(focusKey ? [focusKey] : [])] });
      atList = located.atList.slice(0, keepList.length).filter((at) => at !== null);
      focusAt = focusKey ? located.atList.at(-1) ?? -1 : -1;
      if (seq !== searchSeq) return;
    }
    runInAction(() => {
      store.search = { id: said.searchId, total: said.total, ms: said.ms, generation: said.generation, problem: '', isBusy: false, key };
      blockDoneSet.clear();
      // the same query made again: the rows read stay drawn until the new ones replace them (nothing
      // flashes empty); a new query starts with none
      if (!isRefresh) store.rowByAt.clear();
      else for (const at of [...store.rowByAt.keys()]) if (at >= said.total) store.rowByAt.delete(at);
      if (isRefresh) {
        const rangeList = atList.sort((a, b) => a - b).reduce((list, at) => {
          const last = list.at(-1);
          if (last && last[1] === at - 1) last[1] = at; else list.push([at, at]);
          return list;
        }, []);
        store.selection = { rangeList, focus: focusAt, anchor: focusAt };
      } else {
        store.selection = selectionEmpty();
        store.scrollKey += 1;
      }
    });
  } catch (error) {
    if (seq !== searchSeq) return;
    runInAction(() => {
      store.search.isBusy = false;
      store.search.problem = error.message;
      store.search.key = key;
    });
  }
}

// a row read of the search shown now (a row of an older one may still be drawn there, until replaced)
export function rowFreshAt(at) {
  const row = store.rowByAt.get(at);
  return row && row.searchId === store.search.id ? row : null;
}

function selectedKeyList() {
  const list = [];
  for (const [start, end] of store.selection.rangeList) {
    for (let at = start; at <= end && list.length < 2000; at += 1) {
      const key = rowFreshAt(at)?.key;
      if (key) list.push(key);
    }
  }
  return list;
}

// ---- the icons of the file manager -------------------------------------------------------------

// What the file manager shows for each row (doc/fsch_impl_window.md#icons), asked of the window: the icon
// of its type first (nothing read: a folder, a file of its extension), then a file's own where its type
// has them (a program, a shortcut with its arrow, an icon file, a folder) asked by its path, out of the
// way of the first. Kept for as long as the page is open. Elsewhere than in the window, the page's own marks
export const icon = observable({
  // until the window says it has none (a page in a browser: its first ask is refused)
  isSupported: true,
  // the picture of a key (a data URL of a PNG)
  imageByKey: new Map(),
  // 'dir' | 'ext:pdf' → its key (null: the system has none)
  keyByType: new Map(),
  // path → the key of the file's own icon (null: not read; its type's stands)
  keyByPath: new Map(),
});
// the types whose files each have their own icon, asked by path; what is being asked
const iconOwnTypeSet = new Set();
const iconTypeAskSet = new Set();
const iconPathAskSet = new Set();
const ICON_PATH_KEPT_MAX = 50000;
const ICON_ASK_CHUNK = 64;

const extOf = (name) => {
  const at = name.lastIndexOf('.');
  return at > 0 ? name.slice(at + 1).toLowerCase() : '';
};
export const iconTypeOf = (row) => (row.isDir ? 'dir' : `ext:${extOf(row.name)}`);

async function iconCall(rowList, isByType) {
  try {
    const said = await call('shell/icons', { itemList: rowList.map((row) => ({ path: row.path, isDir: row.isDir })), isByType, keyKnownList: [...icon.imageByKey.keys()] });
    if (!said?.isSupported) {
      icon.isSupported = false;
      return null;
    }
    runInAction(() => { for (const [key, url] of Object.entries(said.imageByKey ?? {})) icon.imageByKey.set(key, url); });
    return said.iconList ?? [];
  } catch {
    // a page in a browser: no window to ask
    icon.isSupported = false;
    return null;
  }
}

export async function iconsNeed(rowList) {
  if (!icon.isSupported || !rowList.length) return;
  // a type not met yet: one row of it, asked by type
  const typeAsk = new Map();
  for (const row of rowList) {
    const type = iconTypeOf(row);
    if (!icon.keyByType.has(type) && !iconTypeAskSet.has(type) && !typeAsk.has(type)) typeAsk.set(type, row);
  }
  if (typeAsk.size) {
    for (const type of typeAsk.keys()) iconTypeAskSet.add(type);
    const said = await iconCall([...typeAsk.values()], true);
    for (const type of typeAsk.keys()) iconTypeAskSet.delete(type);
    if (!said) return;
    runInAction(() => {
      [...typeAsk.keys()].forEach((type, at) => {
        icon.keyByType.set(type, said[at]?.key ?? null);
        if (said[at]?.isOwn) iconOwnTypeSet.add(type);
      });
    });
  }
  // a file's own icon: of the types having them, not of a row gone from the disk
  const pathAsk = rowList.filter((row) => !row.isGone && iconOwnTypeSet.has(iconTypeOf(row)) && !icon.keyByPath.has(row.path) && !iconPathAskSet.has(row.path));
  if (!pathAsk.length) return;
  if (icon.keyByPath.size > ICON_PATH_KEPT_MAX) icon.keyByPath.clear();
  for (const row of pathAsk) iconPathAskSet.add(row.path);
  for (let at = 0; at < pathAsk.length; at += ICON_ASK_CHUNK) {
    const chunk = pathAsk.slice(at, at + ICON_ASK_CHUNK);
    const said = await iconCall(chunk, false);
    for (const row of chunk) iconPathAskSet.delete(row.path);
    if (!said) return;
    runInAction(() => chunk.forEach((row, index) => icon.keyByPath.set(row.path, said[index]?.key ?? null)));
  }
}

// rows in sight: read a block at a time, each block once per search
export function rowsNeed(start, end) {
  const searchId = store.search.id;
  if (!searchId) return;
  for (let block = Math.floor(start / ROW_BLOCK); block * ROW_BLOCK < end; block += 1) {
    const blockKey = `${searchId}:${block}`;
    if (blockDoneSet.has(blockKey)) continue;
    blockDoneSet.add(blockKey);
    call('search/rows', { searchId, offset: block * ROW_BLOCK, limit: ROW_BLOCK }).then((said) => {
      if (store.search.id !== searchId) return;
      runInAction(() => {
        // a row is written only where it differs from what is drawn: a search made again shows no change
        // where nothing changed
        for (const row of said.rowList) {
          // a row of a location read again since (no key): the search is made again just below
          if (!row.key) continue;
          const before = store.rowByAt.get(row.at);
          const fresh = { ...row, searchId };
          if (!before || !rowIsSame(before, fresh)) store.rowByAt.set(row.at, fresh);
          else before.searchId = searchId;
        }
        store.rowVersion += 1;
      });
      iconsNeed(said.rowList.filter((row) => row.key));
      if (said.isStale) searchRun({ isRefresh: true });
    }).catch(() => {
      blockDoneSet.delete(blockKey);
    });
  }
}

const ROW_FIELD_LIST = ['key', 'path', 'isDir', 'isGone', 'size', 'mtime'];
const rowIsSame = (one, two) => ROW_FIELD_LIST.every((field) => one[field] === two[field])
  && JSON.stringify(one.nameMark) === JSON.stringify(two.nameMark) && JSON.stringify(one.folderMark) === JSON.stringify(two.folderMark);

export function sortChange(by) {
  store.sort = store.sort.by === by ? { by, isDesc: !store.sort.isDesc } : { by, isDesc: by === 'size' || by === 'modified' };
  searchRun({ isRefresh: true });
}

export function selectionSet(next) {
  store.selection = next;
}

export const selectedCount = () => rangeListCount(store.selection.rangeList);

// the paths of what is selected: from the rows read, else asked of the core
export async function selectedPathList() {
  const list = [];
  let isAllRead = true;
  for (const [start, end] of store.selection.rangeList) {
    for (let at = start; at <= end; at += 1) {
      const row = rowFreshAt(at);
      if (!row) { isAllRead = false; break; }
      if (row.path) list.push(row.path);
    }
    if (!isAllRead) break;
  }
  if (isAllRead) return list;
  const said = await call('search/paths', { searchId: store.search.id, rangeList: toJS(store.selection.rangeList) });
  return said.pathList;
}

// ---- what is done with what was found: each makes the query a recent one ----

async function recentTouch() {
  try {
    await call('recent/touch', { query: toJS(store.query) });
    recentRead();
  } catch {
    // a query not kept as recent loses nothing else
  }
}

async function act(work) {
  try {
    await work();
    recentTouch();
  } catch (error) {
    store.noticeSet('error', error.message);
  }
}

const OPEN_MAX = 20;

export function resultOpen(at) {
  return act(async () => {
    let pathList = [];
    if (at !== undefined && at !== null) {
      const row = rowFreshAt(at);
      pathList = row ? [row.path].filter(Boolean) : (await call('search/paths', { searchId: store.search.id, rangeList: [[at, at]] })).pathList;
    } else {
      pathList = await selectedPathList();
    }
    if (!pathList.length) return;
    if (pathList.length > OPEN_MAX) throw new Error(t('{count} are selected: at most {max} are opened at once.', { count: pathList.length, max: OPEN_MAX }));
    await call('shell/open', { pathList });
  });
}

export function resultReveal() {
  return act(async () => {
    const pathList = await selectedPathList();
    if (!pathList.length) return;
    await call('shell/reveal', { pathList: pathList.slice(0, 200) });
  });
}

const tail = (path) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
const folderOf = (path) => {
  const at = Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/'));
  if (at <= 0) return path;
  // a drive's root keeps its separator: Z:\ of Z:\a.txt
  return /^[A-Za-z]:$/.test(path.slice(0, at)) ? path.slice(0, at + 1) : path.slice(0, at);
};

// what of the selected is copied as text: name | path | folder
export function resultCopyText(what) {
  return act(async () => {
    const pathList = await selectedPathList();
    if (!pathList.length) return;
    const lineList = pathList.map((path) => (what === 'name' ? tail(path) : what === 'folder' ? folderOf(path) : path));
    const text = [...new Set(lineList)].join('\r\n');
    await textCopy(text);
    const word = { name: 'Copied {count} names.', path: 'Copied {count} paths.', folder: 'Copied {count} folder paths.' }[what];
    store.noticeSet('success', lineList.length === 1 ? t('Copied: {text}', { text }) : t(word, { count: lineList.length }));
  });
}

// the selected put on the clipboard as files: pasted in the file manager, copied (or moved, isCut)
export function resultCopyFiles(isCut = false) {
  return act(async () => {
    const pathList = await selectedPathList();
    if (!pathList.length) return;
    if (!isWindow) throw new Error(t('Files are put on the clipboard by the window of the app; here, copy their paths.'));
    const said = await call('shell/copyFiles', { pathList, isCut });
    if (!said.isFiles) await textCopy(said.text ?? pathList.join('\n'));
    store.noticeSet('success', isCut ? t('{count} cut: paste them in a folder to move them.', { count: pathList.length }) : t('{count} copied: paste them in a folder or another program.', { count: pathList.length }));
  });
}

// the selected dragged out of the window, as from the file manager (the pointer's button is down)
export function resultDragOut() {
  if (!isWindow) return;
  act(async () => {
    const pathList = await selectedPathList();
    if (!pathList.length) return;
    await call('shell/dragOut', { pathList });
  });
}

// ---- bookmarks ----

export async function bookmarkRead() {
  try {
    const said = await call('bookmark/list');
    runInAction(() => { store.bookmarkList = said.itemList; });
  } catch (error) {
    store.noticeSet('error', error.message);
  }
}

export const bookmarkOf = (id) => store.bookmarkList.find((one) => one.id === id) ?? null;
export const versionLastOf = (item) => item?.versionList?.at(-1) ?? null;

// the bookmarks of a folder (null: the bar), in the person's order
export const bookmarkChildrenOf = (parentId) => rankSort(store.bookmarkList.filter((one) => (one.parentId ?? null) === parentId), (one) => one.rank);

// every bookmark, each folder's in order, a folder before what it holds (what the bar and the tree take)
export function bookmarkFlatList() {
  const out = [];
  const walk = (parentId) => {
    for (const one of bookmarkChildrenOf(parentId)) {
      out.push(one);
      if (one.kind === 'folder') walk(one.id);
    }
  };
  walk(null);
  return out;
}

export const bookmarkActive = () => bookmarkOf(store.bookmarkActiveId);

// the query differs from the newest version of the bookmark it was taken from
export const bookmarkIsChanged = () => {
  const item = bookmarkActive();
  return Boolean(item) && queryKey(versionLastOf(item)?.query) !== queryKey(store.query);
};

export function bookmarkOpen(item, version = null) {
  const said = version ? item.versionList.find((one) => one.version === version) : versionLastOf(item);
  if (!said) return;
  store.query = queryOf(toJS(said.query));
  store.bookmarkActiveId = item.id;
  store.isAdvancedOpen = store.isAdvancedOpen || !exprIsEmpty(store.query.expr);
  searchRun();
}

// where a thing dropped or made goes: its rank, and the ranks its neighbours get with it
function placeRankOf(id, { parentId = null, beforeId, afterId } = {}) {
  const siblingList = bookmarkChildrenOf(parentId).map((one) => one.id).filter((one) => one !== id);
  let index = siblingList.length;
  if (beforeId) index = Math.max(0, siblingList.indexOf(beforeId));
  else if (afterId) index = siblingList.indexOf(afterId) + 1;
  const said = rankMove({ idList: siblingList, rankOf: (one) => bookmarkOf(one)?.rank, movedIdList: [id], index });
  const rankById = said.data.rankById;
  return { rank: rankById[id] ?? bookmarkOf(id)?.rank ?? null, rankList: Object.entries(rankById).filter(([one]) => one !== id).map(([one, rank]) => ({ id: one, rank })) };
}

// the query as it is now, bookmarked at once under its words (renamed after, in its dialog)
export async function bookmarkAdd({ query = toJS(store.query), place = {}, isActive = true } = {}) {
  try {
    const temporaryId = '__new__';
    const { rank, rankList } = placeRankOf(temporaryId, place);
    const said = await call('bookmark/add', { query, parentId: place.parentId ?? null, rank, rankList });
    await bookmarkRead();
    if (isActive) store.bookmarkActiveId = said.item.id;
    store.noticeSet('success', t('Bookmarked as {name}.', { name: said.item.name }));
    return said.item;
  } catch (error) {
    store.noticeSet('error', error.message);
    return null;
  }
}

export async function bookmarkFolderAdd(parentId = null) {
  try {
    const { rank, rankList } = placeRankOf('__new__', { parentId });
    const said = await call('bookmark/folderAdd', { name: t('New folder'), parentId, rank, rankList });
    await bookmarkRead();
    return said.item;
  } catch (error) {
    store.noticeSet('error', error.message);
    return null;
  }
}

export async function bookmarkMove(item, place) {
  try {
    const { rank, rankList } = placeRankOf(item.id, place);
    await call('bookmark/move', { id: item.id, parentId: place.parentId ?? null, rank, rankList });
  } catch (error) {
    store.noticeSet('error', error.message);
  }
  await bookmarkRead();
}

export async function bookmarkUpdate(param) {
  try {
    const said = await call('bookmark/update', param);
    await bookmarkRead();
    return said.item;
  } catch (error) {
    store.noticeSet('error', error.message);
    return null;
  }
}

// the query as it is now kept as the newest version of the bookmark it was taken from
export async function bookmarkVersionSave() {
  const item = bookmarkActive();
  if (!item || !bookmarkIsChanged()) return;
  const saved = await bookmarkUpdate({ id: item.id, query: toJS(store.query) });
  if (saved) store.noticeSet('success', t('{name}: version {version} kept.', { name: saved.name, version: versionLastOf(saved).version }));
}

export async function bookmarkVersionRestore(item, version) {
  try {
    const said = await call('bookmark/versionRestore', { id: item.id, version });
    await bookmarkRead();
    if (store.bookmarkActiveId === item.id) bookmarkOpen(bookmarkOf(item.id));
    store.noticeSet('success', t('{name}: version {version} taken back as version {next}.', { name: said.item.name, version, next: versionLastOf(said.item).version }));
  } catch (error) {
    store.noticeSet('error', error.message);
  }
}

export async function bookmarkRemove(item) {
  try {
    await call('bookmark/remove', { id: item.id });
    if (store.bookmarkActiveId && !bookmarkOf(store.bookmarkActiveId)) store.bookmarkActiveId = null;
  } catch (error) {
    store.noticeSet('error', error.message);
  }
  await bookmarkRead();
  if (store.bookmarkActiveId && !bookmarkOf(store.bookmarkActiveId)) store.bookmarkActiveId = null;
}

// ---- recent queries ----

export async function recentRead() {
  try {
    const said = await call('recent/list');
    runInAction(() => { store.recentList = said.itemList; });
  } catch {
    // shown as none
  }
}

// the recent ones shown: those no bookmark holds as its newest version
export function recentShownList() {
  const keptSet = new Set(store.bookmarkList.filter((one) => one.kind === 'query').map((one) => queryKey(versionLastOf(one)?.query)));
  return store.recentList.filter((one) => !keptSet.has(queryKey(one.query)));
}

export function recentOpen(recent) {
  store.query = queryOf(toJS(recent.query));
  store.bookmarkActiveId = null;
  store.isAdvancedOpen = store.isAdvancedOpen || !exprIsEmpty(store.query.expr);
  searchRun();
}

export async function recentRemove(recent) {
  await call('recent/remove', { key: recent.key }).catch((error) => store.noticeSet('error', error.message));
  recentRead();
}

export async function recentClear() {
  await call('recent/clear').catch((error) => store.noticeSet('error', error.message));
  recentRead();
}

// ---- locations ----

export async function locationAdd(param) {
  try {
    const said = await call('location/add', param);
    await statusRead();
    store.noticeSet('success', t('{path} is added: it is being read.', { path: said.location.path }));
    return said.location;
  } catch (error) {
    store.noticeSet('error', error.message);
    return null;
  }
}

export async function locationUpdate(id, patch) {
  try {
    await call('location/update', { id, ...patch });
  } catch (error) {
    store.noticeSet('error', error.message);
  }
  await statusRead();
}

export async function locationRemove(id) {
  try {
    await call('location/remove', { id });
  } catch (error) {
    store.noticeSet('error', error.message);
  }
  await statusRead();
  searchRun({ isRefresh: true });
}

export async function locationRescan(id = '') {
  try {
    await call('location/rescan', { id });
  } catch (error) {
    store.noticeSet('error', error.message);
  }
  statusRead();
}

export async function ntfsHelperStart() {
  try {
    const said = await call('ntfs/helperStart');
    if (said?.task !== 'installed') store.noticeSet('info', t('Windows asks for permission: the drives are read again once it is given.'));
  } catch (error) {
    store.noticeSet('error', error.message);
  }
  statusRead();
}

// the task set up once (Windows asks now, and never again at a start), or taken away
export async function ntfsTaskSet(isOn) {
  store.busy.ntfsTask = true;
  try {
    const said = await call(isOn ? 'ntfs/taskInstall' : 'ntfs/taskRemove');
    store.noticeSet('success', said.task === 'installed' ? t('Set up: local NTFS drives are read fast at every start, Windows asking nothing.') : t('The setup is taken away: Windows asks again at a start.'));
    if (isOn && !said.isReady) await ntfsHelperStart();
  } catch (error) {
    store.noticeSet('error', error.message);
  }
  store.busy.ntfsTask = false;
  statusRead();
}

// what to give another program or an AI agent to use File Search (doc/fsch_impl_api.md)
export function apiCommandOf(kind) {
  const cli = store.info?.cliPath ?? (store.info?.platform === 'windows' ? 'fsch.exe' : 'fsch');
  const quoted = cli.includes(' ') ? `"${cli}"` : cli;
  if (kind === 'mcp') return `claude mcp add file-search -- ${quoted} mcp`;
  if (kind === 'cli') return `${quoted} search report 2026 --limit 20`;
  return store.info?.localApi?.file ?? '';
}

export async function apiInfoRead() {
  try {
    const info = await call('app/info');
    runInAction(() => { store.info = info; });
  } catch {
    // kept as it was
  }
}
