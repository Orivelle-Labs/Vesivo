// Run after editing overview-lake.svg. Keep the lake static and the birds live.
// Rasterizing hundreds of paths and the paper filter at launch stalls WKWebView.
import { chromium } from '@playwright/test';
import { readFileSync, writeFileSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const assets = fileURLToPath(new URL('../client/assets/', import.meta.url));
const temp = fileURLToPath(new URL('../.local/tmp/', import.meta.url));
mkdirSync(temp, { recursive: true });
const work = mkdtempSync(join(temp, 'lake-'));
let browser;
try {
  browser = await chromium.launch({
    executablePath: process.env.VESIVO_UI_CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    env: { ...process.env, HOME: work, TMPDIR: work },
    args: ['--disable-background-networking', '--disable-component-update', '--disable-sync', '--disable-extensions'],
  });
  const page = await browser.newPage({ offline: true });
  const image = await page.evaluate(async svg => {
    // Tasks and the menu bar still use the complete SVG.
    const lake = new DOMParser().parseFromString(svg, 'image/svg+xml');
    lake.getElementById('birds').remove();
    const source = new Image();
    source.src = 'data:image/svg+xml,' + encodeURIComponent(new XMLSerializer().serializeToString(lake));
    await source.decode();
    const canvas = document.createElement('canvas');
    // The largest header is 988 × 186 CSS pixels. Retain the viewBox ratio.
    canvas.width = 2080;
    canvas.height = 494;
    canvas.getContext('2d').drawImage(source, 0, 0, canvas.width, canvas.height);
    return canvas.toDataURL('image/webp', .97);
  }, readFileSync(join(assets, 'overview-lake.svg'), 'utf8'));
  if (!image.startsWith('data:image/webp;base64,')) throw Error('WebP encoding unavailable');
  writeFileSync(join(assets, 'overview-lake.webp'), Buffer.from(image.split(',')[1], 'base64'));
} finally {
  await browser?.close();
  rmSync(work, { recursive: true, force: true });
}
