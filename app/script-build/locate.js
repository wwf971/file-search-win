// Where what the page is built of is, found before anything is built (doc/fsch_impl_build.md#what-the-page-takes):
//
//   react-comp-misc   the Material UI kit the page is drawn with. FSCH_REACT_COMP_MISC, else the
//                     checkout beside the year folders ({workspace}/2025/react-comp-misc), else the copy
//                     react-doc itself uses (the link of its frontend's dependency)
const fs = require('node:fs');
const path = require('node:path');

const APP_DIR = path.join(__dirname, '..');
// file-search/main/app -> the folder of the app -> rust-apps -> the year -> the workspace
const WORKSPACE_DIR = path.join(APP_DIR, '..', '..', '..', '..', '..');

function locate(what, why, envName, candidateList, markFile) {
  const env = process.env[envName];
  const list = [...(env ? [path.resolve(env)] : []), ...candidateList];
  const found = list.find((dir) => fs.existsSync(path.join(dir, markFile)));
  if (found) return fs.realpathSync(found);
  throw new Error(`${what} is not found (${why}). Tried, in order:\n${list.map((dir) => `  ${dir}`).join('\n')}\nSet ${envName} to its folder.`);
}

const reactCompMiscLocate = () => locate('react-comp-misc', 'the page is drawn with its Material UI kit', 'FSCH_REACT_COMP_MISC', [
  path.join(WORKSPACE_DIR, '2025', 'react-comp-misc'),
  path.join(WORKSPACE_DIR, '2026', 'react-doc', 'main', 'frontend', 'node_modules', '@wwf971', 'react-comp-misc'),
], path.join('mui', 'index.jsx'));

module.exports = { APP_DIR, reactCompMiscLocate };
