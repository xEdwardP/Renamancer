import { useEffect, useRef } from 'react';
import { RotateCcw, ScanSearch, ShieldCheck } from 'lucide-react';
import type { BatchReport, RecoveryState } from '../../types';
import { Notice } from '../../components/Notice';
import { ReportDetails, ReportSummary } from '../resultado/BatchResult';

export function Recovery({ recovery, previousReport, cleanupIssue, busy, onCheck, onResolve }: {
  recovery: RecoveryState; previousReport: BatchReport | null; cleanupIssue: string | null;
  busy: boolean; onCheck(): void; onResolve(keep: boolean): void;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  const actions = useRef<HTMLDivElement>(null);
  const activated = useRef<string | null>(null);
  const entered = useRef(false);
  useEffect(() => {
    if (busy || (entered.current && !activated.current)) return;
    const available = (action: string) => actions.current?.querySelector<HTMLButtonElement>(
      '[data-action="' + action + '"]:not(:disabled)',
    );
    const previous = activated.current ? available(activated.current) : null;
    (previous ?? available('revert') ?? available('check') ?? heading.current)?.focus();
    activated.current = null;
    entered.current = true;
  }, [recovery, busy]);
  const invoke = (action: string, callback: () => void) => {
    activated.current = action;
    callback();
  };
  const pending = recovery.status === 'pending';
  const checkLabel = recovery.status === 'cleanupPending' ? 'Reintentar limpieza' : 'Volver a comprobar';
  const currentReport = pending ? recovery.report : recovery.status === 'cleanupPending' ? recovery.report : null;
  const report = currentReport ?? previousReport;
  const lotId = 'lotId' in recovery ? recovery.lotId : report?.lotId;
  return (
    <section className="panel batch-panel" aria-labelledby="recovery-title">
      <h1 ref={heading} tabIndex={-1} id="recovery-title">{pending ? 'Lote interrumpido' : 'Comprobar recuperación'}</h1>
      {lotId && <p className="muted">Lote <code>{lotId}</code></p>}
      {busy && <Notice tone="info">Comprobando el lote…</Notice>}
      {'reason' in recovery && <Notice tone={recovery.status === 'unreadable' ? 'error' : 'warning'}>{recovery.reason}</Notice>}
      {recovery.status === 'busy' && <Notice tone="info">Otra operación está usando el diario.</Notice>}
      {cleanupIssue && <Notice tone="warning">{cleanupIssue}</Notice>}
      {report && <ReportSummary report={report} historical={!currentReport} />}
      <div ref={actions} className="batch-actions">
        {pending && (
          <>
            <button data-action="revert" className="select primary"
              disabled={busy || !recovery.canRevert} onClick={() => invoke('revert', () => onResolve(false))}>
              <RotateCcw size={17} aria-hidden="true" />Revertir
            </button>
            <button data-action="keep" className="select" disabled={busy || !recovery.canKeep}
              onClick={() => invoke('keep', () => onResolve(true))}>
              <ShieldCheck size={17} aria-hidden="true" />Dejar el lote como está
            </button>
          </>
        )}
        <button data-action="check" className="select" disabled={busy} onClick={() => invoke('check', onCheck)}>
          <ScanSearch size={17} aria-hidden="true" />{checkLabel}
        </button>
      </div>
      {report && <ReportDetails report={report} />}
    </section>
  );
}
