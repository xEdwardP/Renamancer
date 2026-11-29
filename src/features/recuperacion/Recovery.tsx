import { useEffect, useRef } from 'react';
import type { RecoveryState } from '../../types';
import { ReportDetails } from '../resultado/BatchResult';

export function Recovery({ recovery, busy, onCheck, onResolve }: {
  recovery: RecoveryState; busy: boolean; onCheck(): void; onResolve(keep: boolean): void;
}) {
  const preferred = useRef<HTMLButtonElement>(null);
  useEffect(() => { if (!busy) preferred.current?.focus(); }, [recovery, busy]);
  const pending = recovery.status === 'pending';
  const checkLabel = recovery.status === 'cleanupPending' ? 'Reintentar limpieza' : 'Volver a comprobar';
  return (
    <section className="panel batch-panel" aria-labelledby="recovery-title" aria-busy={busy}>
      <h1 id="recovery-title">{pending ? 'Lote interrumpido' : 'Comprobar recuperación'}</h1>
      {busy && <p role="status">Comprobando el lote…</p>}
      {'reason' in recovery && <p>{recovery.reason}</p>}
      {recovery.status === 'busy' && <p>Otra operación está usando el diario.</p>}
      {pending && <ReportDetails report={recovery.report} />}
      <div className="batch-actions">
        {pending && (
          <>
            <button ref={recovery.canRevert ? preferred : undefined} className="select primary"
              disabled={busy || !recovery.canRevert} onClick={() => onResolve(false)}>Revertir</button>
            <button className="select" disabled={busy || !recovery.canKeep}
              onClick={() => onResolve(true)}>Dejar el lote como está</button>
          </>
        )}
        <button ref={!pending || !recovery.canRevert ? preferred : undefined} className="select" disabled={busy} onClick={onCheck}>
          {checkLabel}
        </button>
      </div>
    </section>
  );
}
