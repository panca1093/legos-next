import type { ReactNode, Ref } from 'react';
import { SendButton } from 'virtual:legos-design-system';
import { AttachmentList, AttachmentPicker, type FileSelection } from './ComposerAttachments';
import { ComposerEditor, type ComposerHandle } from './ComposerEditor';

type Props = {
  editorRef?: Ref<ComposerHandle>;
  value: string;
  onChange: (value: string) => void;
  label: string;
  placeholder: string;
  maxLength?: number;
  files: FileSelection[];
  onFiles: (files: FileSelection[]) => void;
  fileError: string;
  onFileError: (error: string) => void;
  quotes?: ReactNode;
  disabled?: boolean;
  canSend: boolean;
  sendLabel: string;
  sendTitle: string;
  onSubmit: () => void;
  onEnter: (modified: boolean) => void;
  onStop?: () => void;
  metaLeft?: ReactNode;
  metaRight?: ReactNode;
  metaClassName?: string;
};

/** Shared chat composer used by both workspace conversations and task pages. */
export function ChatComposer({
  editorRef, value, onChange, label, placeholder, maxLength = 20_000,
  files, onFiles, fileError, onFileError, quotes,
  disabled, canSend, sendLabel, sendTitle, onSubmit, onEnter, onStop,
  metaLeft, metaRight, metaClassName,
}: Props) {
  return <form className="lx-composer lx-composer-grow studio-composer" onSubmit={(event) => { event.preventDefault(); onSubmit(); }}>
    <div className="lx-composer-card">
      {quotes}
      <AttachmentList files={files} disabled={disabled} onChange={onFiles} />
      <ComposerEditor ref={editorRef} value={value} onChange={onChange} label={label} maxLength={maxLength}
        placeholder={placeholder} onEnter={onEnter} />
      {fileError && <p role="alert" className="form-error">{fileError}</p>}
      <div className="lx-composer-bar composer-toolbar">
        <AttachmentPicker files={files} disabled={disabled} onChange={onFiles} onError={onFileError} />
        <div className="composer-actions">
          <SendButton type="submit" label={sendLabel} title={sendTitle} disabled={!canSend} onStop={onStop} />
        </div>
      </div>
    </div>
    {(metaLeft || metaRight) && <div className={`composer-meta${metaClassName ? ` ${metaClassName}` : ''}`}>
      <div className="composer-scope">{metaLeft}</div>
      {metaRight && <div className="composer-pickers">{metaRight}</div>}
    </div>}
  </form>;
}
