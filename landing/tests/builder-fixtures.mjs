// SPDX-License-Identifier: GPL-3.0-only
// Synthetic inputs shared by the Node and browser tests. No APK is checked in.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../..', import.meta.url));
export const version = readFileSync(join(root, 'VERSION'), 'utf8').trim();
export const digest = data => createHash('sha256').update(data).digest('hex');

export function writeFixtures(dir) {
  mkdirSync(dir, { recursive: true });
  execFileSync('python3', [join(root, 'tests/package_fixtures.py'), dir]);
}

export function base(cpu, machine) {
  const elf = Buffer.alloc(64);
  elf.write('\x7fELF\x02\x01');
  elf.writeUInt16LE(machine, 18);
  return Buffer.concat([elf, Buffer.from('\0SHIRAZ-RUST-BASE-1 ' + cpu + ' ' + version + '\n')]);
}
