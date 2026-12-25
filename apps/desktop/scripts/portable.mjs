// Runs before the installers are made (see tauri.conf.json). Puts a copy of the program that needs
// no installation next to the Windows installer.
import { copyFileSync, mkdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

if (process.platform === 'win32') {
  const root = join(dirname(fileURLToPath(import.meta.url)), '../../..');
  const conf = JSON.parse(readFileSync(join(root, 'apps/desktop/src-tauri/tauri.conf.json'), 'utf8'));
  const release = join(root, 'target/release');
  const target = join(release, 'bundle/nsis', `${conf.productName}_${conf.version}_x64-portable.exe`);
  mkdirSync(dirname(target), { recursive: true });
  copyFileSync(join(release, 'kotha-desktop.exe'), target);
  console.log(`Portable copy: ${target}`);
}
