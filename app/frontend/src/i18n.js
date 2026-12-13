// The words of the pages, in the language they are shown in (doc/fsch_impl_ui.md#words): written in
// English where they are drawn, t(text, values), and said in Japanese and Chinese by i18n-ja.js and
// i18n-zh.js, keyed by the English text. The language is the one set (app.language), else the system's;
// the page is told it (themeLanguageSet: its lang and the fonts of its Chinese and Japanese characters).
import { observable } from 'mobx';
import { JA_COMPONENTS } from '@wwf971/react-comp-misc/mui/i18n-ja.js';
import { ZH_COMPONENTS } from '@wwf971/react-comp-misc/mui/i18n-zh.js';
import { themeLanguageSet } from '@wwf971/react-comp-misc/mui/theme.js';
import { JA } from './i18n-ja.js';
import { ZH } from './i18n-zh.js';

const systemLanguage = () => {
  const said = typeof navigator !== 'undefined' ? String(navigator.language ?? '').toLowerCase() : '';
  return said.startsWith('ja') ? 'ja' : said.startsWith('zh') ? 'zh' : 'en';
};
// the language a test asks for (?language=ja), before the one set
const asked = new URLSearchParams(typeof window !== 'undefined' ? window.location.search : '').get('language');

// the values of app.language, each in its own words; short: what the language button of the menu bar shows
export const LANGUAGE_LIST = [
  { id: 'auto', label: 'System' }, { id: 'en', label: 'English' }, { id: 'zh', label: '简体中文', short: '中文' }, { id: 'ja', label: '日本語' },
];
const languageOf = (said) => (['en', 'ja', 'zh'].includes(said) ? said : systemLanguage());

export const language = observable({ id: languageOf(asked) });
themeLanguageSet(language.id);

// the language set in the settings ('auto': the system's); a test's own stays
export function languageSet(said) {
  if (!asked) language.id = languageOf(said);
  themeLanguageSet(language.id);
}

const DICTIONARY = { ja: { ...JA_COMPONENTS, ...JA }, zh: { ...ZH_COMPONENTS, ...ZH } };

const fill = (text, values) => (values ? String(text).replace(/\{(\w+)\}/g, (whole, name) => (values[name] === undefined ? whole : String(values[name]))) : text);

// a text in the language shown; what is no text (a number, an element) is answered as it is
export function t(text, values) {
  if (typeof text !== 'string') return text;
  const found = DICTIONARY[language.id]?.[text];
  return fill(found ?? text, values);
}

// the English texts of a list that a language has no words for (tests/i18n.test.mjs)
export const missingList = (languageId, textList) => textList.filter((text) => DICTIONARY[languageId]?.[text] === undefined);
