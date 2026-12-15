// Publishes the one release of File Search (doc/fsch_impl_build.md#releasing): while the project is
// young there are no version numbers, only `latest`, replaced by each release. The Windows build is
// made (unless --no-build), zipped as FileSearch-windows-x64.zip (app\FileSearch.exe and app\fsch.exe:
// the data folder is made beside app\ when it runs), the release and the tag `latest` before it taken
// away, the tag put on the commit checked out (which must be on GitHub already), and the release made
// again with the zip.
//
//   node script-build/release-latest.js [--no-build]
//
// Needs gh (logged in to the account owning the repository) and zip.
const { execFileSync, spawnSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');

const APP_DIR = path.join(__dirname, '..');
const REPO_DIR = path.join(APP_DIR, '..');
const TAG = 'latest';
const ASSET = 'FileSearch-windows-x64';

const run = (command, argList, option = {}) => {
  console.log(`  = ${command} ${argList.join(' ')}`);
  return execFileSync(command, argList, { cwd: REPO_DIR, stdio: option.isQuiet ? 'pipe' : 'inherit', encoding: 'utf8' });
};
const read = (command, argList) => execFileSync(command, argList, { cwd: REPO_DIR, encoding: 'utf8' }).trim();

// the time it was made, with its zone: 2026-12-13 23:40 +09
function timeText(date) {
  const offset = -date.getTimezoneOffset();
  const local = new Date(date.getTime() + offset * 60000).toISOString();
  const abs = Math.abs(offset);
  return `${local.slice(0, 10)} ${local.slice(11, 16)} ${offset >= 0 ? '+' : '-'}${String(Math.floor(abs / 60)).padStart(2, '0')}${abs % 60 ? String(abs % 60).padStart(2, '0') : ''}`;
}

function main() {
  const repo = read('gh', ['repo', 'view', '--json', 'nameWithOwner', '--jq', '.nameWithOwner']);
  const commit = read('git', ['rev-parse', 'HEAD']);
  const subject = read('git', ['log', '-1', '--format=%s']);
  // the tag names a commit GitHub has
  const branch = read('git', ['rev-parse', '--abbrev-ref', 'HEAD']);
  const remote = spawnSync('git', ['branch', '-r', '--contains', commit], { cwd: REPO_DIR, encoding: 'utf8' }).stdout.trim();
  if (!remote) throw new Error(`${commit.slice(0, 7)} (${branch}) is not on GitHub yet: push it first`);
  const dirty = read('git', ['status', '--porcelain']);
  if (dirty) console.log(`note: what is not committed is in the build, not in the commit the tag names:\n${dirty}`);

  if (!process.argv.includes('--no-build')) run('node', [path.join('app', 'script-build', 'run-build.js'), 'win']);
  const buildDir = path.join(APP_DIR, 'build', 'win');
  const stageDir = path.join(APP_DIR, 'build', 'release');
  fs.rmSync(stageDir, { recursive: true, force: true });
  fs.mkdirSync(path.join(stageDir, ASSET, 'app'), { recursive: true });
  for (const name of ['FileSearch.exe', 'fsch.exe']) {
    const from = path.join(buildDir, name);
    if (!fs.existsSync(from)) throw new Error(`${from} is not built: node script-build/run-build.js win`);
    fs.copyFileSync(from, path.join(stageDir, ASSET, 'app', name));
  }
  execFileSync('zip', ['-qr', `${ASSET}.zip`, ASSET], { cwd: stageDir, stdio: 'inherit' });
  const zip = path.join(stageDir, `${ASSET}.zip`);

  const notes = `The one release of File Search: an instant file search for Windows, inspired by [Everything](https://www.voidtools.com/) (an independent program, not affiliated with voidtools). There are no version numbers yet: this release is replaced by the next one.

Built from ${commit.slice(0, 7)} (${subject}), ${timeText(new Date())}.

**Download** \`${ASSET}.zip\`, unzip it anywhere and run \`app\\FileSearch.exe\`. It keeps its data in the folder \`data\` beside \`app\`. Windows 10 or 11 (x64) with the WebView2 runtime (part of Windows 11).

- Add the drives and folders to search (Settings › Locations), a mapped network drive included: its paths stay as you mapped them (\`Z:\\…\`).
- Words joined by spaces (any order), quotes, \`|\`, \`!\`, wildcards, regular expressions; names or whole paths; conditions on size, date, extension and folder.
- Local NTFS drives can be read from their file table and followed by their change journal (Settings › General: read local NTFS drives fast; the administrator's permission can be given once).
- Bookmarks with versions, in folders, after them the recent queries.
- Open, show in folder, copy or cut the files, drag them to other programs, copy their names and paths.
- \`app\\fsch.exe\`: the command line (\`fsch search report 2026\`) and an MCP server for AI agents (\`fsch mcp\`).
- English, 简体中文, 日本語.
`;
  const notesFile = path.join(stageDir, 'notes.md');
  fs.writeFileSync(notesFile, notes);

  // the release before, and its tag, taken away; the tag put on this commit
  spawnSync('gh', ['release', 'delete', TAG, '--repo', repo, '--yes', '--cleanup-tag'], { cwd: REPO_DIR, stdio: 'inherit' });
  run('git', ['tag', '-f', TAG, commit]);
  run('git', ['push', '-f', 'origin', `refs/tags/${TAG}`]);
  run('gh', ['release', 'create', TAG, zip, '--repo', repo, '--title', 'File Search (latest)', '--notes-file', notesFile, '--verify-tag', '--latest']);
  console.log(`released: https://github.com/${repo}/releases/tag/${TAG}`);
  console.log(`download: https://github.com/${repo}/releases/download/${TAG}/${ASSET}.zip`);
}

try {
  main();
} catch (error) {
  console.error(`the release failed: ${error.message}`);
  process.exit(1);
}
