import { useEffect, useRef } from 'react';
import { CircleAlert, CircleCheck, CircleMinus, House, Info, RotateCcw, ScanSearch, TriangleAlert } from 'lucide-react';
import type { BatchReport, ReportRow } from '../../types';
import { Notice } from '../../components/Notice';

const titles = {
  preparationFailed: 'El lote no pudo comenzar',
  applied: 'Renombrado terminado',
  reverted: 'Lote revertido',
  kept: 'Se conservó el estado actual',
  pending: 'Quedan archivos por comprobar',
};

const statusLabels: Record<ReportRow['status'], string> = {
  applied: 'Renombrado',
  restored: 'Restaurado',
  failedWithoutMove: 'Falló antes de cambiar',
  unchangedAfterInterruption: 'Sin cambio comprobado',
  notAttempted: 'Sin intentar',
  omitted: 'Omitido',
  pending: 'Pendiente',
};

const rowIcons = {
  applied: CircleCheck, restored: RotateCcw, failedWithoutMove: CircleAlert,
  unchangedAfterInterruption: Info, notAttempted: CircleMinus, omitted: CircleMinus, pending: TriangleAlert,
};

const tones = {
  preparationFailed: 'error', applied: 'success', reverted: 'warning', kept: 'info', pending: 'warning',
} as const;

export function ReportSummary({ report, historical = false }: { report: BatchReport; historical?: boolean }) {
  const applied = report.rows.filter(row => row.status === 'applied').length;
  return (
    <Notice tone={historical ? 'info' : tones[report.batchStatus]}>
      {historical && <strong>Último informe disponible. </strong>}
      {report.batchStatus === 'applied'
        ? (applied === 1 ? 'Se renombró 1 archivo.' : `Se renombraron ${applied} archivos.`)
        : titles[report.batchStatus] + '.'}
      {report.incident && <p>{report.incident.message}</p>}
    </Notice>
  );
}

export function ReportDetails({ report }: { report: BatchReport }) {
  const counts = new Map<ReportRow['status'], number>();
  for (const row of report.rows) counts.set(row.status, (counts.get(row.status) ?? 0) + 1);
  return (
    <>
      <ul className="batch-counts">{[...counts].map(([status, count]) =>
        <li key={status}><strong>{count}</strong> {statusLabels[status]}</li>)}</ul>
      {report.rows.length > 0 && (
        <div className="batch-table table-scroll" tabIndex={0} role="region" aria-label="Estado de los archivos">
          <table>
            <thead><tr><th scope="col">Nombre original</th><th scope="col">Nombre comprobado</th><th scope="col">Nombre esperado</th><th scope="col">Estado</th></tr></thead>
            <tbody>{report.rows.map((row, index) => {
              const Icon = rowIcons[row.status];
              return (
              <tr key={index}>
                <td className="mono">{row.originalName}</td>
                <td className="mono">{row.currentName ?? (row.status === 'pending' ? 'Ubicación incierta' : '—')}</td>
                <td className="mono">{row.expectedName ?? row.proposedName ?? '—'}</td>
                <td><span className="report-status"><Icon size={16} aria-hidden="true" />{statusLabels[row.status]}</span>
                  {row.reason && <p className="muted">{row.reason}</p>}</td>
              </tr>
              );
            })}</tbody>
          </table>
        </div>
      )}
    </>
  );
}

export function BatchResult({ report, cleanupIssue, checking, partialWithoutJournal, onHome, onRecover }: {
  report: BatchReport; cleanupIssue: string | null; checking: boolean; partialWithoutJournal: boolean;
  onHome(): void; onRecover(): void;
}) {
  const title = useRef<HTMLHeadingElement>(null);
  const actions = useRef<HTMLDivElement>(null);
  const triggeredCheck = useRef(false);
  useEffect(() => title.current?.focus(), []);
  const canCheck = !!cleanupIssue || (report.batchStatus === 'pending' && !partialWithoutJournal);
  useEffect(() => {
    if (triggeredCheck.current && !checking) {
      triggeredCheck.current = false;
      (actions.current?.querySelector('button') ?? title.current)?.focus();
    }
  }, [checking, canCheck]);
  return (
    <section className="panel batch-panel" aria-labelledby="result-title">
      <h1 ref={title} tabIndex={-1} id="result-title">{titles[report.batchStatus]}</h1>
      <ReportSummary report={report} />
      {cleanupIssue && <Notice tone="warning">{cleanupIssue}</Notice>}
      {partialWithoutJournal && <Notice tone="warning">No queda un diario disponible. Comprueba los archivos antes de iniciar otro lote.</Notice>}
      {checking && <Notice tone="info">Comprobando el diario…</Notice>}
      <div ref={actions} className="batch-actions">
        {canCheck
          ? <button className="select primary" disabled={checking} onClick={() => { triggeredCheck.current = true; onRecover(); }}>
              <ScanSearch size={17} aria-hidden="true" />Comprobar recuperación
            </button>
          : <button className="select primary" onClick={onHome}><House size={17} aria-hidden="true" />Volver a Inicio</button>}
      </div>
      <ReportDetails report={report} />
    </section>
  );
}
