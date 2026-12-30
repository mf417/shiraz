// SPDX-License-Identifier: GPL-3.0-only
// Test the shipped HTML, WebRTC transport, real encoder and control channel.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtemp, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from '@playwright/test';

const web = fileURLToPath(new URL('../../build/bin/shiraz-web', import.meta.url));
const blue = [19, 100, 171];
const green = [41, 189, 92];

async function frame(root, rgb) {
  const temp = join(root, 'new.ppm');
  await writeFile(temp, Buffer.concat([Buffer.from('P6\n360 640\n255\n'), Buffer.alloc(360 * 640 * 3, Buffer.from(rgb))]));
  await rename(temp, join(root, 'frame.ppm'));
}

async function start(root, attach, t) {
  const args = ['--root', root, '--listen', '127.0.0.1:0'];
  if (attach) args.push('--attach-session', root);
  const env = { ...process.env, SHIRAZ_DATA_ROOT: join(root, 'data'), XDG_CACHE_HOME: join(root, 'cache') };
  delete env.SHIRAZ_WEB_TOKEN;
  const server = spawn(web, args, { env, stdio: ['ignore', 'ignore', 'pipe'] });
  let log = '';
  server.stderr.on('data', chunk => {
    log = (log + chunk).slice(-4096);
  });
  const done = once(server, 'exit');
  t.after(async () => {
    if (server.exitCode === null) server.kill('SIGINT');
    await done;
    if (log.split('\n').length > 2) t.diagnostic(log);
  });
  for (let attempt = 0; attempt < 200; attempt++) {
    const url = log.match(/http:\/\/127\.0\.0\.1:\d+/);
    if (url) return url[0];
    if (server.exitCode !== null) break;
    await delay(50);
  }
  throw Error('Could not launch shiraz-web. ' + log);
}

async function visibleColor(page, colors, timeout = 15000) {
  await page.waitForFunction(
    colors => {
      const video = document.querySelector('#frame');
      if (video.readyState < 2) return false;
      const ctx = document.createElement('canvas').getContext('2d');
      ctx.drawImage(video, 0, 0, 1, 1);
      const pixel = ctx.getImageData(0, 0, 1, 1).data;
      // Allow small changes from VP8 and RGB to YUV conversion.
      return colors.some(rgb => rgb.every((value, i) => Math.abs(pixel[i] - value) < 12));
    },
    colors,
    { timeout }
  );
}

async function session(t, apk) {
  const root = await mkdtemp(join(tmpdir(), 'shiraz-webrtc-'));
  const input = join(root, 'input.txt');
  let browser, heartbeat;
  try {
    if (!apk) {
      const pulse = () => writeFile(join(root, 'active'), '');
      await writeFile(input, '', { mode: 0o600 });
      await frame(root, blue);
      await pulse();
      heartbeat = setInterval(pulse, 2000);
    }
    const url = await start(root, !apk, t);
    browser = await chromium.launch({ executablePath: process.env.SHIRAZ_TEST_CHROMIUM || undefined });
    const page = await browser.newPage();
    page.on('pageerror', err => t.diagnostic(err.message));
    await page.goto(url);
    const screen = page.locator('#screen.ready');
    try {
      if (apk) {
        await page.locator('#apk').setInputFiles(apk);
        await page.locator('#send').click();
      }
      await screen.waitFor({ timeout: 30000 });
      await visibleColor(page, [blue], apk ? 90000 : 15000);
      await screen.click();
      if (!apk) await frame(root, green);
      await visibleColor(page, [green]);
      await page.keyboard.press('ArrowRight');
      if (apk) {
        // Android may use the first key for focus and draw a translucent highlight.
        await page.keyboard.press('ArrowRight');
        await visibleColor(page, [
          [235, 134, 66],
          [241, 171, 123]
        ]);
        await page.locator('#stop').click();
        await screen.waitFor({ state: 'hidden', timeout: 15000 });
      } else {
        for (let attempt = 0; attempt < 100; attempt++) {
          const commands = await readFile(input, 'utf8');
          if (commands.includes('keyup "Right"')) {
            assert.match(commands, /fingerdown 0 .* 1\n/);
            assert.match(commands, /fingerup 0 .* 1\n/);
            assert.match(commands, /keydown "Right"\nkeyup "Right"\n/);
            return;
          }
          await delay(50);
        }
        assert.fail('Missing key release on control channel');
      }
    } catch (error) {
      t.diagnostic(await page.locator('#status').textContent());
      t.diagnostic(
        (
          await page
            .locator('#log')
            .textContent({ timeout: 1000 })
            .catch(() => '')
        ).slice(-1000)
      );
      throw error;
    }
  } finally {
    clearInterval(heartbeat);
    await browser?.close();
    await rm(root, { recursive: true, force: true });
  }
}

test('stream frames and send mouse and keyboard events over WebRTC', { timeout: 75000 }, t => session(t));
if (process.env.SHIRAZ_TEST_WEB_APK) {
  test('upload, run and control the sandboxed tap APK', { timeout: 210000 }, t => session(t, process.env.SHIRAZ_TEST_WEB_APK));
}
