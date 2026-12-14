// `npm run tauri …`: the Tauri CLI, except that `dev` builds use
// src-tauri/tauri.dev.conf.json, a separate app id, so a development copy
// keeps its own library, sources, logins and webview cookies apart from an
// installed release. Pass your own `--config` to skip that.
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const args = process.argv.slice(2);
if (args[0] === 'dev' && !args.some((a) => a === '-c' || a.startsWith('--config'))) {
  args.push('--config', fileURLToPath(new URL('../src-tauri/tauri.dev.conf.json', import.meta.url)));
}
const cli = fileURLToPath(new URL('../node_modules/@tauri-apps/cli/tauri.js', import.meta.url));
const { status } = spawnSync(process.execPath, [cli, ...args], { stdio: 'inherit' });
process.exit(status ?? 1);
