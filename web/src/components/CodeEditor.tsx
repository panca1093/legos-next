import { EditorState } from '@codemirror/state';
import { Decoration, EditorView, GutterMarker, WidgetType, gutter, highlightActiveLine, highlightActiveLineGutter, lineNumbers } from '@codemirror/view';
import { HighlightStyle, StreamLanguage, syntaxHighlighting, type StreamParser } from '@codemirror/language';
import { go } from '@codemirror/legacy-modes/mode/go';
import { javascript, json, typescript } from '@codemirror/legacy-modes/mode/javascript';
import { python } from '@codemirror/legacy-modes/mode/python';
import { rust } from '@codemirror/legacy-modes/mode/rust';
import { shell } from '@codemirror/legacy-modes/mode/shell';
import { standardSQL } from '@codemirror/legacy-modes/mode/sql';
import { toml } from '@codemirror/legacy-modes/mode/toml';
import { yaml } from '@codemirror/legacy-modes/mode/yaml';
import { highlightTree, tagHighlighter, tags } from '@lezer/highlight';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { AgentMark, Button } from 'virtual:legos-design-system';

export type ReviewNote = { id: string; line: number; author: string; text: string; fixer?: string; onFix?: () => Promise<boolean> };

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

const inlineHighlighter = tagHighlighter([
  { tag: tags.keyword, class: 'tok-kw' },
  { tag: [tags.string, tags.regexp], class: 'tok-str' },
  { tag: [tags.typeName, tags.function(tags.variableName), tags.number, tags.bool], class: 'tok-fn' },
  { tag: tags.comment, class: 'tok-cm' },
]);

export function highlightedCode(code: string, language: string): ReactNode[] {
  const parser = languages[language.toLowerCase()]?.[1];
  if (!parser) return [code];
  const out: ReactNode[] = [];
  let at = 0;
  highlightTree(StreamLanguage.define(parser).parser.parse(code), inlineHighlighter, (from, to, cls) => {
    if (from > at) out.push(code.slice(at, from));
    out.push(<span className={cls} key={from}>{code.slice(from, to)}</span>);
    at = to;
  });
  if (at < code.length) out.push(code.slice(at));
  return out;
}

const highlighting = syntaxHighlighting(HighlightStyle.define([
  { tag: tags.keyword, color: 'var(--code-kw)' },
  { tag: [tags.string, tags.regexp], color: 'var(--code-str)' },
  { tag: [tags.typeName, tags.function(tags.variableName), tags.number, tags.bool], color: 'var(--code-fn)' },
  { tag: tags.comment, class: 'code-comment' },
]));

class ChangedLineMarker extends GutterMarker {
  elementClass = 'code-line-changed';
}

const changedLine = new ChangedLineMarker();

class NoteWidget extends WidgetType {
  constructor(readonly element: HTMLDivElement) { super(); }
  toDOM() { return this.element; }
}

function ReviewNoteCard({ note, onBack }: { note: ReviewNote; onBack?: () => void }) {
  const [pending, setPending] = useState(false);
  async function askForFix() {
    if (!note.onFix || pending) return;
    setPending(true);
    try { if (await note.onFix() !== false) onBack?.(); }
    finally { setPending(false); }
  }
  return <div className="code-review-note" role="note">
    <AgentMark name={note.author} role="reviewer" size="sm" iconOnly />
    <div className="code-review-body">
      <div><strong>{note.author}</strong><span>Review note on line {note.line}</span></div>
      <p>{note.text}</p>
    </div>
    {note.onFix && <Button variant="accent" size="sm" className="review-fix-button" disabled={pending} onClick={() => void askForFix()}>
      {note.fixer ? `Ask ${note.fixer} to fix` : 'Ask for a fix'}
    </Button>}
  </div>;
}

export function CodeEditor({ content, language = '', notes, added, onLine, onBack, onChange, label }: {
  onChange?: (text: string) => void;
  label?: string;
  content: string;
  language?: string;
  notes?: readonly ReviewNote[];
  added?: ReadonlySet<number>;
  onLine?: (line: number) => void;
  onBack?: () => void;
}) {
  const container = useRef<HTMLDivElement>(null);
  const editor = useRef<EditorView | null>(null);
  const initial = useRef(content);
  initial.current = content;
  const changed = useRef(onChange);
  changed.current = onChange;
  const editable = Boolean(onChange);
  const lineChanged = useRef(onLine);
  lineChanged.current = onLine;
  const widgets = useMemo(() => (notes || []).map((note) => {
    const element = document.createElement('div');
    element.className = 'code-review-widget';
    return { note, element };
  }), [notes]);

  useEffect(() => {
    if (!container.current) return;
    const parser = languages[language.toLowerCase()]?.[1];
    const state = EditorState.create({
      doc: initial.current,
      extensions: [
        EditorState.readOnly.of(!editable),
        EditorView.editable.of(editable),
        EditorView.contentAttributes.of({ tabindex: '0', 'aria-label': label ?? 'Read-only source', ...(editable ? { role: 'textbox' } : {}) }),
        ...(editable ? [EditorView.lineWrapping, EditorView.updateListener.of(update => {
          if (update.docChanged) changed.current?.(update.state.doc.toString());
        })] : []),
        ...(parser ? [StreamLanguage.define(parser), highlighting] : []),
        gutter({
          class: 'code-change-gutter',
          renderEmptyElements: true,
          lineMarker: (view, line) => added?.has(view.state.doc.lineAt(line.from).number) ? changedLine : null,
        }),
        lineNumbers(),
        highlightActiveLine(),
        highlightActiveLineGutter(),
        EditorView.decorations.compute(['doc'], (state) => Decoration.set(widgets
          .filter(({ note }) => note.line >= 1 && note.line <= state.doc.lines)
          .map(({ note, element }) => Decoration.widget({ widget: new NoteWidget(element), block: true, side: 1 })
            .range(state.doc.line(note.line).to)), true)),
        EditorView.updateListener.of(({ state, selectionSet }) => {
          if (selectionSet) lineChanged.current?.(state.doc.lineAt(state.selection.main.head).number);
        }),
      ],
    });
    const view = new EditorView({ state, parent: container.current });
    editor.current = view;
    const first = widgets[0]?.note.line;
    if (first && first <= state.doc.lines) {
      const anchor = state.doc.line(first).from;
      view.dispatch({ selection: { anchor }, effects: EditorView.scrollIntoView(anchor) });
    } else lineChanged.current?.(1);
    return () => view.destroy();
  }, [language, widgets, added, editable, label, editable ? null : content]);

  useEffect(() => {
    const view = editor.current;
    if (editable && view && content !== view.state.doc.toString()) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: content } });
    }
  }, [content, editable]);

  return <div className="code-viewport" ref={container}>
    {widgets.map(({ note, element }) => createPortal(<ReviewNoteCard note={note} onBack={onBack} />, element, note.id))}
  </div>;
}
