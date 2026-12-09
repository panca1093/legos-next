import type { ReactNode } from 'react';
import { TriangleAlert } from 'lucide-react';

export function ApprovalCard({ title, aside, children, actions }: { title: string; aside?: ReactNode; children: ReactNode; actions: ReactNode }) {
  return <section className="permission-card">
    <div className="permission-head">
      <TriangleAlert size={16} aria-hidden />
      <span className="permission-needs">Needs you</span>
      <span className="permission-title">{title}</span>
      {aside}
    </div>
    <div className="permission-body">{children}</div>
    <div className="permission-foot">{actions}</div>
  </section>;
}
