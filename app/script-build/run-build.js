// Builds File Search into what is delivered (doc/fsch_impl_build.md):
//
//   node script-build/run-build.js mac     build/mac/FileSearch.app   (tauri build: the app of this machine)
//   node script-build/run-build.js win     build/win/FileSearch.exe   one file, built on macOS for Windows,
//                                          and fsch.exe beside it (the command line of programs and agents)
//
// The page is built first (vite), then the window with the page inside it (tauri build). For Windows
// the Rust side is cross-compiled: the target x86_64-pc-windows-msvc, linked by cargo-xwin against the
// Windows SDK and CRT it fetches, with LLVM's tools (clang-cl, lld-link, llvm-rc: brew install llvm lld).
// No installer is made (--no-bundle): the executable is the whole of the tool.
//
// A file made again with the same bytes gives way to the one already in the output and keeps its time,
// so a delivery sends it only when it changed (as the builds of the other apps do: placeKeepingUnchanged).
const { execFileSync, spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const APP_DIR = path.join(__dirname, '..');
const TOOL_DIR = path.join(APP_DIR, '..');
const EXE_NAME = 'FileSearch';
const WIN_TARGET = 'x86_64-pc-windows-msvc';

// where the tools of the build are, beside what the shell already knows: cargo (rustup puts it in
// ~/.cargo/bin and may not be on the PATH of the shell that starts this), LLVM and lld of Homebrew
function buildEnv() {
  const extra = [path.join(os.homedir(), '.cargo', 'bin')];
  for (const formula of ['llvm', 'lld']) {
    const found = spawnSync('brew', ['--prefix', formula], { encoding: 'utf8' });
    if (found.status === 0 && fs.existsSync(path.join(found.stdout.trim(), 'bin'))) extra.push(path.join(found.stdout.trim(), 'bin'));
  }
  return { ...process.env, PATH: [...extra, process.env.PATH].join(path.delimiter) };
}

function run(command, argList, env) {
  console.log(`  = ${command} ${argList.join(' ')}`);
  execFileSync(command, argList, { cwd: APP_DIR, stdio: 'inherit', env });
}

function toolCheck(env, command, why) {
  const found = spawnSync('which', [command], { encoding: 'utf8', env });
  if (found.status !== 0) throw new Error(`${command} is not found: ${why}`);
}

// a file of the build put into the output: left as it is there (with its time) when its bytes are the same
function placeKeepingUnchanged(from, to) {
  fs.mkdirSync(path.dirname(to), { recursive: true });
  if (fs.existsSync(to) && fs.statSync(to).size === fs.statSync(from).size && fs.readFileSync(to).equals(fs.readFileSync(from))) {
    console.log(`  unchanged: ${path.relative(APP_DIR, to)}`);
    return;
  }
  fs.copyFileSync(from, to);
  console.log(`  written: ${path.relative(APP_DIR, to)} (${(fs.statSync(to).size / 1024 / 1024).toFixed(1)} MB)`);
}

function buildWin(env) {
  toolCheck(env, 'cargo', 'install Rust (https://rustup.rs)');
  toolCheck(env, 'cargo-xwin', 'cargo install cargo-xwin --locked');
  toolCheck(env, 'clang-cl', 'brew install llvm');
  toolCheck(env, 'lld-link', 'brew install lld');
  const targetList = spawnSync('rustup', ['target', 'list', '--installed'], { encoding: 'utf8', env }).stdout ?? '';
  if (!targetList.split('\n').includes(WIN_TARGET)) throw new Error(`the Rust target ${WIN_TARGET} is not installed: rustup target add ${WIN_TARGET}`);
  run('npx', ['tauri', 'build', '--runner', 'cargo-xwin', '--target', WIN_TARGET, '--no-bundle'], env);
  placeKeepingUnchanged(path.join(TOOL_DIR, 'target', WIN_TARGET, 'release', `${EXE_NAME}.exe`), path.join(APP_DIR, 'build', 'win', `${EXE_NAME}.exe`));
  // the command line beside it (doc/fsch_impl_api.md): a program of the console, which a script or an
  // AI agent runs and waits for
  run('cargo', ['xwin', 'build', '--release', '-p', 'fsch', '--bin', 'fsch', '--target', WIN_TARGET], env);
  placeKeepingUnchanged(path.join(TOOL_DIR, 'target', WIN_TARGET, 'release', 'fsch.exe'), path.join(APP_DIR, 'build', 'win', 'fsch.exe'));
}

function buildMac(env) {
  toolCheck(env, 'cargo', 'install Rust (https://rustup.rs)');
  run('npx', ['tauri', 'build', '--bundles', 'app'], env);
  const from = path.join(TOOL_DIR, 'target', 'release', 'bundle', 'macos', `${EXE_NAME}.app`);
  const to = path.join(APP_DIR, 'build', 'mac', `${EXE_NAME}.app`);
  fs.rmSync(to, { recursive: true, force: true });
  fs.mkdirSync(path.dirname(to), { recursive: true });
  fs.cpSync(from, to, { recursive: true, verbatimSymlinks: true });
  console.log(`  written: ${path.relative(APP_DIR, to)}`);
}

function main() {
  const packageList = process.argv.slice(2).filter((arg) => !arg.startsWith('--'));
  if (!packageList.length || packageList.some((one) => !['mac', 'win'].includes(one))) {
    console.error('node script-build/run-build.js <mac | win>...');
    process.exit(2);
  }
  if (process.argv.includes('--clear-build-dir')) fs.rmSync(path.join(APP_DIR, 'build'), { recursive: true, force: true });
  const env = buildEnv();
  if (!fs.existsSync(path.join(APP_DIR, 'node_modules'))) run('npm', ['install', '--no-audit', '--no-fund'], env);
  for (const one of packageList) {
    console.log(`build: ${one}`);
    if (one === 'win') buildWin(env);
    else buildMac(env);
  }
}

try {
  main();
} catch (error) {
  console.error(`the build failed: ${error.message}`);
  process.exit(1);
}
