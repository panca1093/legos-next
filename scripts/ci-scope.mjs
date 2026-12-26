#!/usr/bin/env node
// Decides which checks a change needs. Usage: git diff --name-only --no-renames <base> | node scripts/ci-scope.mjs
import { readFileSync, realpathSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

// The scripts of verify-legos start a server with sample data, which the journeys check covers.
const NOTHING = /\.md$|^\.claude\/|^docs\/(?!design-system\/)|^\.agents\/(?!skills\/verify-legos\/scripts\/)/;
const SERVER = /^server\//;
const WEB = /^(web|docs\/design-system|src-tauri)\//;
const APP = /^src-tauri\/|^web\/package(-lock)?\.json$|^scripts\/build-app\.sh$|^\.github\/workflows\/release\.yml$/;

export function scope(files) {
  const relevant = files.filter((file) => !NOTHING.test(file));
  // An empty list means that the comparison failed, so it runs everything too.
  const everything = files.length === 0 || relevant.some((file) => !SERVER.test(file) && !WEB.test(file));
  return {
    server: everything || relevant.some((file) => SERVER.test(file)),
    web: everything || relevant.some((file) => WEB.test(file)),
    app: relevant.some((file) => APP.test(file)),
  };
}

if (import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  const { server, web, app } = scope(readFileSync(0, 'utf8').split('\n').filter(Boolean));
  console.log(`server=${server}\nweb=${web}\napp=${app}`);
}
