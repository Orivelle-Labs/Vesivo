// Render the approved mark once per target size with the project's pinned Tauri CLI.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { windowsIcon } from './windows.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const icons = join(root, 'src-tauri/icons');
const cli = join(root, 'node_modules/@tauri-apps/cli/tauri.js');
const master = join(root, 'client/assets/vesivo-mark.svg');
const source = readFileSync(master, 'utf8');
const path = source.match(/<path fill="(#[0-9a-f]{6})" d="[^"]+"\/>/i);
if (!path || !source.includes('viewBox="0 0 320 320"')) throw Error('Expected the 320-unit Vesivo mark');
const blue = path[1];
const mark = color => path[0].replace(blue, color);
const svg = (size, body) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 320 320" aria-label="Vesivo">
  ${body}
</svg>
`;
function tile(background, foreground) {
  return svg(1024, `<path fill="${background}" d="M105 6H215
    C244 6 260 6 276 14C289 21 299 31 306 44C314 60 314 76 314 105
    V215C314 244 314 260 306 276C299 289 289 299 276 306C260 314 244 314 215 314
    H105C76 314 60 314 44 306C31 299 21 289 14 276C6 260 6 244 6 215
    V105C6 76 6 60 14 44C21 31 31 21 44 14C60 6 76 6 105 6Z"/>
  <g transform="translate(36.8 40.8) scale(.77)">
    ${mark(foreground)}
  </g>`);
}

const sizes = [16, 20, 24, 32, 40, 48, 64, 72, 96, 120, 128, 144, 152, 160, 167, 180, 192, 256, 384, 512, 768, 1024, 1536, 2048];
const variants = {
  'logo-blue': svg(320, mark(blue)),
  'logo-white': svg(320, mark('#ffffff')),
  'logo-black': svg(320, mark('#000000')),
  'app-icon-light': tile('#fcfcfd', blue),
  'app-icon-dark': tile('#043361', '#ffffff'),
};
const { values } = parseArgs({ options: { export: { type: 'string' } } });
const output = values.export && resolve(values.export);
const tmp = join(root, '.local/tmp');
mkdirSync(tmp, { recursive: true });
const work = mkdtempSync(join(tmp, 'vesivo-icons-'));
const folder = output || work;

function render(name, directory, dimensions = []) {
  execFileSync(process.execPath, [
    cli, 'icon', join(folder, 'SVG', name + '.svg'), '--output', directory,
    ...dimensions.flatMap(size => ['--png', String(size)]),
  ], { cwd: root, env: { ...process.env, TMPDIR: work }, stdio: 'pipe' });
}

// The CLI emits ICNS entries in arbitrary order. Stable ordering avoids binary-only Git changes.
function stableIcns(file) {
  const data = readFileSync(file);
  if (data.toString('ascii', 0, 4) !== 'icns' || data.readUInt32BE(4) !== data.length) {
    throw Error('Invalid ICNS header');
  }
  const entries = [];
  for (let pos = 8; pos < data.length;) {
    const size = data.readUInt32BE(pos + 4);
    if (size < 8 || pos + size > data.length) throw Error('Invalid ICNS entry');
    entries.push(data.subarray(pos, pos + size));
    pos += size;
  }
  return Buffer.concat([data.subarray(0, 8), ...entries.sort(Buffer.compare)]);
}

function inventory(directory) {
  return readdirSync(directory, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile()).map(entry => {
      const file = join(entry.parentPath, entry.name);
      const data = readFileSync(file);
      const item = { path: file.slice(directory.length + 1).replaceAll('\\', '/'),
        bytes: data.length, sha256: createHash('sha256').update(data).digest('hex') };
      if (file.endsWith('.png')) {
        item.width = data.readUInt32BE(16);
        item.height = data.readUInt32BE(20);
        const expected = item.path.startsWith('PNG/') ? Number(entry.name.split('x')[0])
          : item.path.startsWith('platform/') ? 48 : 2048;
        if (item.width !== expected || item.height !== expected || data[24] !== 8 || data[25] !== 6) {
          throw Error(`Invalid RGBA export: ${item.path}`);
        }
      }
      return item;
    }).sort((a, b) => a.path.localeCompare(b.path, 'en'));
}

function finishExport() {
  const names = Object.keys(variants);
  const pngCount = sizes.length * names.length;
  const masterFile = 'SVG/vesivo-mark-master.svg';
  copyFileSync(master, join(folder, masterFile));
  copyFileSync(join(folder, 'SVG/logo-blue.svg'), join(folder, 'vesivo-logo.svg'));
  for (const name of names) {
    copyFileSync(join(folder, 'PNG', name, '2048x2048.png'), join(folder, `vesivo-${name}-2048.png`));
  }
  writeFileSync(join(folder, 'platform/tray-template.svg'), svg(24, mark('#000000')));
  writeFileSync(join(folder, '说明.txt'), `Vesivo 标志与应用图标 · 方案 F

根目录提供五款 2048×2048 PNG 和透明矢量标志 vesivo-logo.svg。
SVG/ 包含可编辑母版 vesivo-mark-master.svg、墨蓝色 ${blue}、白色和黑色透明标志，以及明暗两款应用图标。
PNG/ 按版本收录 16 至 2048 像素共 ${sizes.length} 个尺寸，合计 ${pngCount} 张。每张均从对应 SVG 直接绘制。
勾形和右上方开口为透明留白。深色背景使用白色标志。大图展示与印刷请优先使用 SVG。
platform/ 包含默认浅色应用图标的 ICNS、ICO 和 macOS 菜单栏模板。
render-validation.json 和 manifest.json 记录导出方式、尺寸和 SHA-256。
`);
  const metadata = { method: 'Direct SVG rasterization at each target size', sizes, variants: names, pngCount };
  const json = (name, obj) => writeFileSync(join(folder, name), JSON.stringify(obj, null, 2) + '\n');
  json('render-validation.json', { ...metadata, format: 'RGBA8' });
  const files = inventory(folder);
  if (files.filter(f => f.path.startsWith('PNG/')).length !== pngCount) throw Error('Missing PNG exports');
  json('manifest.json', { master: masterFile, ...metadata, rootLargePngCount: names.length, files });
}

try {
  if (output) mkdirSync(output); // Only export to a new directory.
  mkdirSync(join(folder, 'SVG'));
  mkdirSync(join(folder, 'platform'));
  for (const [name, vector] of Object.entries(variants)) {
    const targets = output ? sizes : { 'logo-black': [48], 'app-icon-light': [256] }[name];
    if (!targets) continue;
    writeFileSync(join(folder, 'SVG', name + '.svg'), vector);
    render(name, join(folder, 'PNG', name), targets);
  }
  const native = join(work, 'native');
  render('app-icon-light', native);
  const template = join(folder, 'platform/tray-template@2x.png');
  copyFileSync(join(folder, 'PNG/logo-black/48x48.png'), template);
  const icns = stableIcns(join(native, 'icon.icns'));
  writeFileSync(join(folder, 'platform/icon.icns'), icns);
  if (output) {
    copyFileSync(join(native, 'icon.ico'), join(folder, 'platform/icon.ico'));
    finishExport();
  }
  writeFileSync(join(icons, 'Vesivo.icns'), icns);
  copyFileSync(join(folder, 'PNG/app-icon-light/256x256.png'), join(icons, 'icon.png'));
  writeFileSync(join(icons, 'icon.ico'), windowsIcon(readFileSync(join(icons, 'icon.png'))));
  copyFileSync(template, join(icons, 'tray-template@2x.png'));
  console.log('Updated Vesivo desktop icons', output ? `and exported ${output}` : '');
} finally {
  rmSync(work, { recursive: true, force: true });
}
