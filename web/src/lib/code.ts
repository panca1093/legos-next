import { useEffect, useState } from 'react';
import { Client, errorText } from './client';
import type { operations } from './schema';

export type Worktree = { id: string; repo: string; branch?: string; path?: string; external?: boolean };
export type FileListing = operations['listFiles']['responses'][200]['content']['application/json'];
export type SourceFile = operations['readFile']['responses'][200]['content']['application/json'];
export type WorktreeDiff = operations['getDiff']['responses'][200]['content']['application/json'];
export type DiffFile = WorktreeDiff['files'][number];

export function previewUrl(id: string, view: 'file' | 'files' | 'diff', query?: Record<string, string>) {
  const params = query && new URLSearchParams(query).toString();
  return `/worktrees/${encodeURIComponent(id)}/${view}${params ? `?${params}` : ''}`;
}

export function usePreview<T>(api: Client, url?: string, refresh?: string | number) {
  const [result, setResult] = useState<{ url: string; data?: T; error?: string }>();
  useEffect(() => {
    if (!url) return;
    let active = true;
    api.request<T>(url).then(({ data }) => {
      if (active) setResult({ url, data });
    }, (error) => {
      if (active) setResult({ url, error: errorText(error) });
    });
    return () => { active = false; };
  }, [api, url, refresh]);
  return result?.url === url ? result : undefined;
}

export const changeName: Record<string, string> = { A: 'Added', M: 'Modified', D: 'Deleted', T: 'Type changed', R: 'Renamed', C: 'Copied' };

type DiffRow = { text: string; old?: number; next?: number; kind?: 'add' | 'remove' | 'hunk' | 'meta' };

export function patchRows(patch: string): DiffRow[] {
  const rows: DiffRow[] = [];
  let old = 0, next = 0, inHunk = false;
  for (const text of patch.replace(/\n$/, '').split('\n')) {
    if (text.startsWith('diff --git ')) inHunk = false;
    const range = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(text);
    if (range) {
      old = Number(range[1]);
      next = Number(range[2]);
      inHunk = true;
      rows.push({ text, kind: 'hunk' });
    } else if (inHunk && text.startsWith('+')) {
      rows.push({ text, next: next++, kind: 'add' });
    } else if (inHunk && text.startsWith('-')) {
      rows.push({ text, old: old++, kind: 'remove' });
    } else if (inHunk && text.startsWith(' ')) {
      rows.push({ text, old: old++, next: next++ });
    } else {
      rows.push({ text, kind: 'meta' });
    }
  }
  return rows.some((row) => row.kind === 'hunk')
    ? rows.filter((row) => row.kind !== 'meta' || row.text.startsWith('\\'))
    : rows;
}
