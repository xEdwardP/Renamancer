import { CircleAlert, CircleCheck, Info, TriangleAlert, X } from 'lucide-react';
import type { ReactNode } from 'react';
import type { NoticeTone } from '../types';

const appearance = {
  success: { label: 'Éxito', Icon: CircleCheck },
  info: { label: 'Información', Icon: Info },
  warning: { label: 'Advertencia', Icon: TriangleAlert },
  error: { label: 'Error', Icon: CircleAlert },
};

export function Notice({ tone, children, onClose, announce = true }: {
  tone: NoticeTone; children: ReactNode; onClose?: () => void; announce?: boolean;
}) {
  const { Icon, label } = appearance[tone];
  return (
    <div className={'notice notice-' + tone}>
      <Icon size={18} aria-hidden="true" />
      <div className="notice-text" role={announce ? (tone === 'error' || tone === 'warning' ? 'alert' : 'status') : undefined}>
        <span className="sr-only">{label}. </span>{children}
      </div>
      {onClose && <button type="button" aria-label="Cerrar aviso" onClick={onClose}><X size={18} aria-hidden="true" /></button>}
    </div>
  );
}
