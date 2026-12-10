// Turns `vite build` output into the design system's Prototype card: one HTML file with the CSS and JS inlined
// and every image pointed at the artifact's uploaded asset, as recorded in design/system/design-system.json.
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const dist = `${root}dist/assets/`;
const system = `${root}../design/system/`;
const out = `${system}components/Prototype/preview.html`;

const index = JSON.parse(readFileSync(`${system}design-system.json`, 'utf8'));
const blobs = new Map();
for (const group of Object.values(index.assetGroups)) {
  for (const file of Object.values(group.files)) blobs.set(file.name, file.blob);
}

const files = readdirSync(dist);
const pick = (ext) => {
  const found = files.filter((f) => f.startsWith('index-') && f.endsWith(ext));
  if (found.length !== 1) throw new Error(`expected one index-*${ext} in dist/assets, found ${found.length}: run vite build first`);
  return readFileSync(dist + found[0], 'utf8');
};
let js = pick('.js');
const css = pick('.css');

const missing = [];
for (const f of files) {
  const m = /^(.+)-[\w-]{8}\.(png|webp|jpe?g|svg|gif)$/.exec(f);
  if (!m) continue;
  const blob = blobs.get(`${m[1]}.${m[2]}`);
  if (!blob) missing.push(`${m[1]}.${m[2]}`);
  else js = js.replaceAll(`/assets/${f}`, `/_blob/${blob}`);
}
if (missing.length) throw new Error(`upload these to the artifact and record them in design-system.json first: ${missing.join(', ')}`);
if (js.includes('/assets/')) throw new Error('the bundle still references /assets/: an asset type this script does not map');
if (css.includes('</style')) throw new Error('the stylesheet contains </style');

writeFileSync(out, `<!-- @dsCard group="Flow" height=860 width=1280 page subtitle="Agent workspace studio: sessions, goals chat, split terminal, Home, onboarding" -->
<!doctype html>
<html>
<head>
<meta charset="utf-8">
<title>Legos Studio — prototype</title>
<link href="https://fonts.googleapis.com/css2?family=Geist:wght@400;500;600;700&family=Geist+Mono:wght@400;500;600&display=swap" rel="stylesheet" />
<style>
${css}
</style>
</head>
<body class="antialiased" style="margin:0;height:860px;overflow:hidden">
<div id="root" style="height:100%"></div>
<script type="module">
${js.replaceAll('</script', '<\\/script')}
</script>
</body>
</html>
`);
console.log(`wrote ${out}`);
