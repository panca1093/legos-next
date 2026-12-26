import type { ReactNode } from 'react';
import { Status } from 'virtual:legos-design-system';
import { SquareTerminal } from 'lucide-react';

export function ApprovalCard({ title, aside, children, actions }: { title: string; aside?: ReactNode; children: ReactNode; actions: ReactNode }) {
  return <section className="permission-card">
    <div className="permission-head">
      <SquareTerminal size={14} aria-hidden />
      <span className="permission-title">{title}</span>
      {aside}
      <Status state="needs" />
    </div>
    <div className="permission-body">{children}</div>
    <div className="permission-foot">{actions}</div>
  </section>;
}
