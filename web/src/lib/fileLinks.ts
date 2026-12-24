export type FileLink = { path: string; line?: number; range: string };

/** Reads a link an agent wrote to a file on its own machine: file:///a/b.ts#L10-L20, /a/b.ts:10-20 or /a/b.ts. */
export function parseFileLink(href: string): FileLink | undefined {
  const raw = href.replace(/^file:\/\/(?=\/)/, '');
  if (!/^\/(?!\/)/.test(raw)) return undefined;
  const [, file, from, to] = /^(.*?)(?:#L?(\d+)(?:C\d+)?(?:-L?(\d+)(?:C\d+)?)?|:(\d+)(?:-(\d+)|(?::\d+)+)?)?$/.exec(raw)!
    .map((value, index, all) => index === 2 ? all[2] ?? all[4] : index === 3 ? all[3] ?? all[5] : value);
  let path = file;
  try { path = decodeURIComponent(file); } catch { /* a literal % in the name */ }
  if (path.endsWith('/') || path.split('/').includes('..')) return undefined;
  return { path, line: from ? Number(from) : undefined, range: from ? `:${from}${to && to !== from ? `-${to}` : ''}` : '' };
}

/** The deepest folder that holds the file wins, so a worktree inside a checkout keeps its own files. */
export function locateFile<T extends { path?: string }>(path: string, roots: readonly T[]) {
  const [root] = roots.filter((item) => item.path && path.startsWith(`${item.path}/`)).sort((a, b) => b.path!.length - a.path!.length);
  return root && { root, path: path.slice(root.path!.length + 1) };
}
