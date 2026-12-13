// The status bar (doc/fsch_impl_ui.md#the-status-bar): how many were found and how fast, how many are
// selected, and what the index holds and is doing (a location being read, one with a problem).
import { observer } from 'mobx-react-lite';
import { StatusBar } from '@wwf971/react-comp-misc/mui/StatusBar.jsx';
import { t } from '../i18n.js';
import { selectedCount, store } from '../store.js';

const count = (value) => Number(value ?? 0).toLocaleString('en-US');

export const StatusLine = observer(function StatusLine() {
  const search = store.search;
  const locationList = store.status.locationList ?? [];
  const reading = locationList.find((one) => one.state === 'scanning' || one.state === 'loading');
  const problem = locationList.find((one) => one.state === 'problem');
  const selected = selectedCount();
  let indexText = t('{count} indexed in {locations} locations', { count: count(store.status.itemCount), locations: locationList.length });
  let tone;
  if (reading) {
    indexText = reading.state === 'loading' ? t('Reading back {path}…', { path: reading.path }) : t('Reading {path}: {count} so far…', { path: reading.path, count: count(reading.progress) });
    tone = 'info';
  } else if (problem) {
    indexText = t('{path}: {problem}', { path: problem.path, problem: problem.problem });
    tone = 'error';
  }
  return (
    <StatusBar label={t('Status')}
      cellList={[
        { id: 'found', text: search.isBusy && !search.id ? t('Searching…') : t('{count} found', { count: count(search.total) }), width: 150 },
        { id: 'time', text: search.id ? t('{ms} ms', { ms: search.ms }) : '', width: 70, title: t('How long the search took') },
        { id: 'selected', text: selected ? t('{count} selected', { count: count(selected) }) : '', width: 130 },
        { id: 'index', text: indexText, isGrow: true, tone, title: t('Locations…'), onClick: () => { store.dialog = { kind: 'settings', tab: 'locations' }; } },
      ]} />
  );
});
