import { EditorState } from '@codemirror/state';
import { Decoration, EditorView, GutterMarker, WidgetType, gutter, highlightActiveLine, lineNumbers } from '@codemirror/view';
import { HighlightStyle, StreamLanguage, syntaxHighlighting, type StreamParser } from '@codemirror/language';
import { go } from '@codemirror/legacy-modes/mode/go';
import { javascript, json, typescript } from '@codemirror/legacy-modes/mode/javascript';
import { python } from '@codemirror/legacy-modes/mode/python';
import { rust } from '@codemirror/legacy-modes/mode/rust';
import { shell } from '@codemirror/legacy-modes/mode/shell';
import { standardSQL } from '@codemirror/legacy-modes/mode/sql';
import { toml } from '@codemirror/legacy-modes/mode/toml';
import { yaml } from '@codemirror/legacy-modes/mode/yaml';
import { tags } from '@lezer/highlight';
import { useEffect, useRef } from 'react';
import { patchRows } from '../lib/code';

export type ReviewNote = { id: string; line: number; author: string; text: string; onFix?: () => Promise<void> };

const languages: Record<string, [string, StreamParser<unknown>?]> = {
  go: ['Go', go], mod: ['Go Module', go], rs: ['Rust', rust],
  js: ['JavaScript', javascript], jsx: ['JavaScript', javascript], mjs: ['JavaScript', javascript],
  ts: ['TypeScript', typescript], tsx: ['TypeScript', typescript], json: ['JSON', json],
  py: ['Python', python], sh: ['Shell', shell], bash: ['Shell', shell], zsh: ['Shell', shell],
  sql: ['SQL', standardSQL], toml: ['TOML', toml], yaml: ['YAML', yaml], yml: ['YAML', yaml], md: ['Markdown'],
};

export function languageName(extension: string) {
  return languages[extension.toLowerCase()]?.[0] || 'Plain text';
}

const highlighting = syntaxHighlighting(HighlightStyle.define([
  { tag: tags.keyword, color: 'var(--code-kw)' },
  { tag: [tags.string, tags.regexp], color: 'var(--code-str)' },
  { tag: [tags.typeName, tags.function(tags.variableName), tags.number, tags.bool], color: 'var(--code-fn)' },
  { tag: tags.comment, color: 'var(--code-cm)' },
]));

class NumberMarker extends GutterMarker {
  constructor(readonly value: string) { super(); }
  eq(other: NumberMarker) { return this.value === other.value; }
  toDOM() { return document.createTextNode(this.value); }
}

class NoteWidget extends WidgetType {
  constructor(readonly note: ReviewNote) { super(); }
  toDOM() {
    const wrapper = document.createElement('div');
    wrapper.className = 'code-review-widget';
    const box = document.createElement('div');
    box.className = 'code-review-note';
    wrapper.append(box);
    box.setAttribute('role', 'note');
    const title = document.createElement('strong');
    title.textContent = `${this.note.author} · Review note on line ${this.note.line}`;
    const text = document.createElement('p');
    text.textContent = this.note.text;
    box.append(title, text);
    if (this.note.onFix) {
      const button = document.createElement('button');
      button.className = 'secondary-button';
      button.type = 'button';
      button.textContent = 'Ask for a fix';
      const fix = this.note.onFix;
      button.onclick = async () => {
        button.disabled = true;
        await fix();
        button.disabled = false;
      };
      box.append(button);
    }
    return wrapper;
  }
}

export function CodeEditor({ content, language = '', diff = false, notes, added, onLine }: {
  content: string;
  language?: string;
  diff?: boolean;
  notes?: readonly ReviewNote[];
  added?: ReadonlySet<number>;
  onLine?: (line: number) => void;
}) {
  const container = useRef<HTMLDivElement>(null);
  const lineChanged = useRef(onLine);
  lineChanged.current = onLine;

  useEffect(() => {
    if (!container.current) return;
    const rows = diff ? patchRows(content) : undefined;
    const doc = rows ? rows.map((row) => row.text).join('\n') : content;
    const parser = languages[language.toLowerCase()]?.[1];
    const lineDecoration = (line: number) => rows?.[line - 1]?.kind || (added?.has(line) ? 'changed' : undefined);
    const state = EditorState.create({
      doc,
      extensions: [
        EditorState.readOnly.of(true),
        EditorView.editable.of(false),
        EditorView.contentAttributes.of({ tabindex: '0', 'aria-label': diff ? 'Unified diff content' : 'Read-only source' }),
        ...(!rows && parser ? [StreamLanguage.define(parser), highlighting] : []),
        rows ? [false, true].map((current) => gutter({
          class: 'code-diff-gutter',
          initialSpacer: () => new NumberMarker('00000'),
          lineMarker: (view, block) => {
            const row = rows[view.state.doc.lineAt(block.from).number - 1];
            return new NumberMarker(String((current ? row?.next : row?.old) ?? ''));
          },
        })) : [lineNumbers(), highlightActiveLine()],
        EditorView.decorations.of((view) => {
          return Decoration.set(view.viewportLineBlocks.flatMap((block) => {
            const line = view.state.doc.lineAt(block.from).number;
            const kind = lineDecoration(line);
            return kind ? [Decoration.line({ class: `code-line-${kind}` }).range(block.from)] : [];
          }));
        }),
        EditorView.decorations.compute(['doc'], (state) => Decoration.set((notes || [])
          .filter(({ line }) => line >= 1 && line <= state.doc.lines)
          .map((note) => Decoration.widget({ widget: new NoteWidget(note), block: true, side: 1 })
            .range(state.doc.line(note.line).to)), true)),
        EditorView.updateListener.of(({ state, selectionSet }) => {
          if (selectionSet) lineChanged.current?.(state.doc.lineAt(state.selection.main.head).number);
        }),
      ],
    });
    const view = new EditorView({ state, parent: container.current });
    const first = notes?.[0]?.line;
    if (first && first <= state.doc.lines) {
      const anchor = state.doc.line(first).from;
      view.dispatch({ selection: { anchor }, effects: EditorView.scrollIntoView(anchor) });
    } else lineChanged.current?.(1);
    return () => view.destroy();
  }, [content, language, diff, notes, added]);

  return <div className="code-viewport" ref={container} />;
}
