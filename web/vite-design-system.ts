import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import type { Plugin } from 'vite';

const componentId = 'virtual:legos-design-system';
const styleId = `${componentId}.css`;
const componentDirectory = new URL('../design/system/components/', import.meta.url);
const previewStyleEnd = '/* Icon */';

export function legosDesignSystem(): Plugin {
  return {
    name: 'legos-design-system',
    enforce: 'pre',
    resolveId(id) {
      if (id === componentId || id === styleId) return `\0${id}`;
    },
    load(id) {
      if (id !== `\0${componentId}` && id !== `\0${styleId}`) return;
      const styles = id.endsWith('.css');
      const filename = fileURLToPath(new URL(styles ? 'bundle.css' : 'bundle.js', componentDirectory));
      this.addWatchFile(filename);
      const source = readFileSync(filename, 'utf8');
      if (styles) {
        const start = source.indexOf(previewStyleEnd);
        if (start < 0) throw new Error('Legos design-system component styles are missing');
        return source.slice(start).replace(/var\(--radius-/g, 'var(--ds-radius-radius-');
      }
      return `import React from 'react';
const window = { React };
${source}
export const { AgentCharacter, AgentMark, ApprovalCard, ChatCorner, Button, Checklist, Composer, SendButton, QueuedMessage, MessageActions, ComposerChip, ComposerMenu, AgentPicker, EffortPicker, WorkContext, DiffView, Field, GoalCard, Icon, IconButton, Kbd, Meter, NewThreadLanding, PromptBar, QuickReplies, Segmented, Select, Status, StatusBar, Stepper, Switch, Tag, Timeline, TourHint, TypeTag, UpdateCard, UsageList } = window.Legos;`;
    },
  };
}
