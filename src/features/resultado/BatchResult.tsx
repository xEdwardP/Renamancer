import { useEffect, useRef } from 'react';
import type { BatchReport, ReportRow } from '../../types';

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

export function ReportDetails({ report }: { report: BatchReport }) {
  const counts = new Map<ReportRow['status'], number>();
  for (const row of report.rows) counts.set(row.status, (counts.get(row.status) ?? 0) + 1);
  return (
    <>
      {report.incident && <p role="status">{report.incident.message}</p>}
      <ul className="batch-counts">{[...counts].map(([status, count]) =>
        <li key={status}><strong>{count}</strong> {statusLabels[status]}</li>)}</ul>
      {report.rows.length > 0 && (
        <div className="batch-table table-scroll" tabIndex={0} role="region" aria-label="Estado de los archivos">
          <table>
            <thead><tr><th scope="col">Nombre original</th><th scope="col">Nombre comprobado</th><th scope="col">Nombre esperado</th><th scope="col">Estado</th></tr></thead>
            <tbody>{report.rows.map((row, index) => (
              <tr key={index}>
                <td className="mono">{row.originalName}</td>
                <td className="mono">{row.currentName ?? (row.status === 'pending' ? 'Ubicación incierta' : '—')}</td>
                <td className="mono">{row.expectedName ?? row.proposedName ?? '—'}</td>
                <td>{statusLabels[row.status]}{row.reason && <p className="muted">{row.reason}</p>}</td>
              </tr>
            ))}</tbody>
          </table>
        </div>
      )}
    </>
  );
}

export function BatchResult({ report, onHome, onRecover }: {
  report: BatchReport; onHome(): void; onRecover(): void;
}) {
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => title.current?.focus(), []);
  return (
    <section className="panel batch-panel" aria-labelledby="result-title">
      <h1 ref={title} tabIndex={-1} id="result-title">{titles[report.batchStatus]}</h1>
      <ReportDetails report={report} />
      <div className="batch-actions">
        {report.batchStatus === 'pending'
          ? <button className="select primary" onClick={onRecover}>Comprobar recuperación</button>
          : <button className="select primary" onClick={onHome}>Volver a Inicio</button>}
      </div>
    </section>
  );
}
