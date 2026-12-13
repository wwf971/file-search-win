// The words of the page (src/i18n.js): every text drawn has its Japanese and its Chinese. The texts are
// found where they are written: t('…') in the page, the labels of the lists of fields, ways of
// comparing and columns (label: '…'), the entries given as pairs (['id', 'Words']), the words of the
// logic expression.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { JA } from '../src/i18n-ja.js';
import { ZH } from '../src/i18n-zh.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const src = path.join(here, '..', 'src');
const read = (file) => fs.readFileSync(file, 'utf8');

export function wordList() {
  const found = new Set();
  const add = (text) => found.add(text.replace(/\\'/g, "'").replace(/\\\\/g, '\\'));
  const fileList = fs.readdirSync(src, { recursive: true }).map(String).filter((name) => /\.jsx?$/.test(name) && !/i18n/.test(name));
  for (const name of fileList) {
    const text = read(path.join(src, name));
    for (const match of text.matchAll(/\bt\(\s*'((?:[^'\\]|\\.)*)'/g)) add(match[1]);
    for (const match of text.matchAll(/\blabel: '((?:[^'\\]|\\.)*)'/g)) if (/^[A-Za-z]/.test(match[1])) add(match[1]);
    for (const match of text.matchAll(/\['[^']*', '([A-Z][^']*)'\]/g)) add(match[1]);
  }
  for (const word of ['and', 'or', 'not ({text})']) add(word);
  return [...found];
}

test('every word of the page has its Japanese and its Chinese', () => {
  const list = wordList();
  assert.ok(list.length > 150, `only ${list.length} words found: the page is read wrong`);
  assert.deepEqual(list.filter((text) => JA[text] === undefined), [], 'no Japanese');
  assert.deepEqual(list.filter((text) => ZH[text] === undefined), [], 'no Chinese');
});

test('a translation keeps the values of its text', () => {
  for (const [name, dictionary] of [['ja', JA], ['zh', ZH]]) {
    for (const [text, said] of Object.entries(dictionary)) {
      const valueList = (one) => [...one.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();
      assert.deepEqual(valueList(said), valueList(text), `${name}: ${text}`);
    }
  }
});

test('the dictionaries hold the same words', () => {
  assert.deepEqual(Object.keys(ZH).sort(), Object.keys(JA).sort());
});
