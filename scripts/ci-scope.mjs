#!/usr/bin/env node
// Decides which checks a change needs. Usage: git diff --name-only <base> | node scripts/ci-scope.mjs
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

export function scope(files) {
  throw new Error('not yet implemented');
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { server, web, app } = scope(readFileSync(0, 'utf8').split('\n').filter(Boolean));
  console.log(`server=${server}\nweb=${web}\napp=${app}`);
}
