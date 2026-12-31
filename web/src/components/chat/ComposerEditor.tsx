import { defaultKeymap, history, historyKeymap, insertNewline } from '@codemirror/commands';
import { Compartment, EditorState, Prec, RangeSetBuilder, Transaction, type Range } from '@codemirror/state';
import { Decoration, EditorView, ViewPlugin, WidgetType, keymap, placeholder, type DecorationSet, type ViewUpdate } from '@codemirror/view';
import { forwardRef, useEffect, useImperativeHandle, useRef } from 'react';

export type ComposerHandle = { focus: () => void; focusEnd: () => void };

const LIST_LINE = /^(\s*)(?:([-*+])|(\d+)([.)]))\s+(.*)$/;
const LIST_PREFIX = /^(\s*)([-*+]|\d+[.)])\s+/;
const FENCE = /^\s*```[^`]*$/;
const INLINE = /`[^`\n]+`|\*\*[^*\n]+\*\*/g;

function listEdit(key: string, shift: boolean, value: string, start: number, end: number) {
  if (key === '`' && start !== end) {
    const selected = value.slice(start, end);
    const wrap = selected.includes('\n') ? ['```\n', '\n```'] : ['`', '`'];
    return { from: start, to: end, text: wrap[0] + selected + wrap[1], select: [start + wrap[0].length, end + wrap[0].length] };
  }
  if (key !== 'Enter' || !shift || start !== end) return undefined;
  const lineStart = value.lastIndexOf('\n', start - 1) + 1;
  const item = LIST_LINE.exec(value.slice(lineStart, start));
  if (!item) return undefined;
  if (!item[5]) return { from: lineStart, to: end, text: '', select: [lineStart, lineStart] };
  const marker = item[2] || `${Number(item[3]) + 1}${item[4]}`;
  const text = `\n${item[1]}${marker} `;
  return { from: start, to: end, text, select: [start + text.length, start + text.length] };
}

function newLine(target: EditorView) {
  const { from, to } = target.state.selection.main;
  const edit = listEdit('Enter', true, target.state.doc.toString(), from, to);
  if (!edit) return insertNewline(target);
  target.dispatch({ changes: { from: edit.from, to: edit.to, insert: edit.text }, selection: { anchor: edit.select[0], head: edit.select[1] }, userEvent: 'input' });
  return true;
}

class Marker extends WidgetType {
  constructor(readonly label: string, readonly width: number) { super(); }
  eq(other: Marker) { return other.label === this.label && other.width === this.width; }
  toDOM() {
    const span = document.createElement('span');
    span.className = 'cm-marker';
    span.textContent = this.label;
    span.style.width = `${this.width}em`;
    return span;
  }
}

function decorate(state: EditorState) {
  const all = new RangeSetBuilder<Decoration>();
  const atomic = new RangeSetBuilder<Decoration>();
  let fenced = false;
  for (let n = 1; n <= state.doc.lines; n++) {
    const line = state.doc.line(n);
    const fence = FENCE.test(line.text);
    if (fence || fenced) {
      all.add(line.from, line.from, Decoration.line({ class: 'cm-fence' }));
      if (fence) fenced = !fenced;
      continue;
    }
    const ranges: Range<Decoration>[] = [];
    const prefix = LIST_PREFIX.exec(line.text);
    if (prefix) {
      const width = prefix[1].length * 0.6 + 1.5;
      const marker = Decoration.replace({ widget: new Marker(/\d/.test(prefix[2]) ? prefix[2] : '•', width) });
      all.add(line.from, line.from, Decoration.line({ attributes: { class: 'cm-list', style: `padding-left: ${width}em; text-indent: -${width}em` } }));
      ranges.push(marker.range(line.from, line.from + prefix[0].length));
      atomic.add(line.from, line.from + prefix[0].length, marker);
    }
    for (const match of line.text.matchAll(INLINE)) {
      const from = line.from + match.index;
      if (prefix && from < line.from + prefix[0].length) continue;
      ranges.push(Decoration.mark({ class: match[0].startsWith('`') ? 'cm-code' : 'cm-bold' }).range(from, from + match[0].length));
    }
    ranges.sort((a, b) => a.from - b.from || a.value.startSide - b.value.startSide);
    for (const range of ranges) all.add(range.from, range.to, range.value);
  }
  return { all: all.finish(), atomic: atomic.finish() };
}

const markdownLook = ViewPlugin.fromClass(class {
  decorations: DecorationSet;
  atomic: DecorationSet;
  constructor(view: EditorView) { ({ all: this.decorations, atomic: this.atomic } = decorate(view.state)); }
  update(update: ViewUpdate) {
    if (update.docChanged) ({ all: this.decorations, atomic: this.atomic } = decorate(update.state));
  }
}, {
  decorations: (plugin) => plugin.decorations,
  provide: (plugin) => EditorView.atomicRanges.of((view) => view.plugin(plugin)?.atomic ?? Decoration.none),
});

export const ComposerEditor = forwardRef<ComposerHandle, {
  value: string;
  onChange: (value: string) => void;
  onEnter: (modified: boolean) => void;
  placeholder: string;
  label: string;
  maxLength: number;
  /** Enter starts a new line, as in a document; only with a modifier it calls `onEnter`. */
  lines?: boolean;
}>(function ComposerEditor(props, ref) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const latest = useRef(props);
  latest.current = props;
  const hint = useRef(new Compartment());

  useImperativeHandle(ref, () => ({
    focus: () => view.current?.focus(),
    focusEnd: () => {
      const editor = view.current;
      if (!editor) return;
      editor.focus();
      editor.dispatch({ selection: { anchor: editor.state.doc.length } });
    },
  }), []);

  useEffect(() => {
    const editor = new EditorView({
      parent: host.current!,
      state: EditorState.create({
        doc: latest.current.value,
        extensions: [
          history(),
          EditorView.lineWrapping,
          hint.current.of(placeholder(latest.current.placeholder)),
          EditorView.contentAttributes.of(() => ({ 'aria-label': latest.current.label })),
          EditorView.contentAttributes.compute(['doc'], (state) => ({ 'data-value': state.doc.toString() })),
          EditorState.transactionFilter.of((tr) => {
            let overflow = tr.docChanged ? tr.newDoc.length - latest.current.maxLength : 0;
            if (overflow <= 0) return tr;
            const edits: { from: number; to: number; insert: string }[] = [];
            tr.changes.iterChanges((from, to, _fromB, _toB, inserted) => edits.push({ from, to, insert: inserted.toString() }));
            for (let i = edits.length - 1; i >= 0 && overflow > 0; i--) {
              const cut = Math.min(overflow, edits[i].insert.length);
              edits[i].insert = edits[i].insert.slice(0, edits[i].insert.length - cut);
              overflow -= cut;
            }
            const changes = tr.startState.changes(edits);
            return [{
              changes,
              selection: tr.startState.selection.map(changes, 1),
              effects: tr.effects,
              scrollIntoView: tr.scrollIntoView,
              userEvent: tr.annotation(Transaction.userEvent) ?? 'input',
              annotations: tr.annotation(Transaction.addToHistory) === false ? Transaction.addToHistory.of(false) : undefined,
            }];
          }),
          markdownLook,
          Prec.highest(keymap.of([
            { key: 'Enter', run: (target) => {
              if (latest.current.lines) return newLine(target);
              latest.current.onEnter(false);
              return true;
            } },
            { key: 'Mod-Enter', run: () => { latest.current.onEnter(true); return true; } },
            { key: 'Ctrl-Enter', run: () => { latest.current.onEnter(true); return true; } },
            { key: 'Shift-Enter', run: newLine },
            { key: '`', run: (target) => {
              const { from, to } = target.state.selection.main;
              const edit = listEdit('`', false, target.state.doc.toString(), from, to);
              if (!edit) return false;
              if (target.state.doc.length - (to - from) + edit.text.length > latest.current.maxLength) return true;
              target.dispatch({ changes: { from: edit.from, to: edit.to, insert: edit.text }, selection: { anchor: edit.select[0], head: edit.select[1] }, userEvent: 'input' });
              return true;
            } },
          ])),
          keymap.of([...historyKeymap, ...defaultKeymap]),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) latest.current.onChange(update.state.doc.toString());
          }),
        ],
      }),
    });
    view.current = editor;
    return () => { editor.destroy(); view.current = null; };
  }, []);

  useEffect(() => {
    const editor = view.current;
    if (editor && editor.state.doc.toString() !== props.value) {
      editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: props.value }, selection: { anchor: props.value.length }, annotations: Transaction.addToHistory.of(false) });
    }
  }, [props.value]);

  useEffect(() => {
    view.current?.dispatch({ effects: hint.current.reconfigure(placeholder(props.placeholder)) });
  }, [props.placeholder, props.label]);

  return <div className="composer-editor" ref={host} />;
});
