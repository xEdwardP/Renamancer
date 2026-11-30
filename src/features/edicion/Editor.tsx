import { AlertTriangle, ArrowDown, ArrowUp, Check, CircleMinus, Eye, Minus, PanelRight, RotateCw, X } from 'lucide-react';
import { useLayoutEffect, useRef, useState } from 'react';
import { checkedDraft } from '../../store/preview';
import type { EditorScreen, NameDraft } from '../../store/preview';
import type { Mode, RowStatus, Rule, Sort, SortColumn } from '../../types';
import { NameEditor } from './NameEditor';
import { RulePanel } from './RulePanel';
import { Notice } from '../../components/Notice';

type Props = {
  screen: EditorScreen;
  rule: Rule;
  sort: Sort;
  excludedIds: string[];
  manualNames: Record<string, string>;
  draft: NameDraft | null;
  advanced: boolean;
  onAdvanced(visible: boolean): void;
  onMode(mode: Mode): void;
  onEdit(rule: Rule): void;
  onSort(column: SortColumn): void;
  onToggleFile(id: string): void;
  onToggleAll(): void;
  onOpenName(id: string): void;
  onEditName(base: string): void;
  onSaveName(): void;
  onCancelName(): void;
  onRestoreName(id: string): void;
  onFocusSelect(): void;
  onRetry(): void;
  applying: boolean;
  picking: boolean;
  onApply(): void;
  onReject(): void;
};

const sizes = new Intl.NumberFormat('es', { maximumFractionDigits: 1 });
const statusLabels = {
  ready: { text: 'Listo', icon: Check },
  unchanged: { text: 'Sin cambios', icon: CircleMinus },
  excluded: { text: 'Excluido', icon: Minus },
  conflict: { text: 'Conflicto', icon: AlertTriangle },
  error: { text: 'Error', icon: AlertTriangle },
};
const columns: { key: SortColumn; label: string }[] = [
  { key: 'name', label: 'Nombre actual' },
  { key: 'type', label: 'Tipo' },
  { key: 'size', label: 'Tamaño' },
];

function formatSize(bytes: number): string {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const unit = bytes < 1024 ? 0 : Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  return sizes.format(bytes / 1024 ** unit) + ' ' + units[unit];
}

function StatusCell({ status, reason }: { status: RowStatus | null; reason?: string | null }) {
  if (!status) return <span className="muted">—</span>;
  const { text, icon: Icon } = statusLabels[status];
  return <span className={'row-status ' + status}><Icon size={16} aria-hidden="true" /><span>{text}{reason && <small>{reason}</small>}</span></span>;
}

export function Editor({
  screen, rule, sort, excludedIds, manualNames, draft, advanced, onAdvanced, onMode,
  onEdit, onSort, onToggleFile, onToggleAll, onOpenName, onEditName, onSaveName,
  onCancelName, onRestoreName, onFocusSelect, onRetry, applying, picking, onApply, onReject,
}: Props) {
  const { selection, orderedIds, view } = screen;
  const rows = 'rows' in view ? view.rows : [];
  const byId = new Map(rows.map((row) => [row.fileId, row]));
  const files = new Map(selection.files.map((file) => [file.id, file]));
  const excluded = new Set(excludedIds);
  const includeAll = useRef<HTMLInputElement>(null);
  const table = useRef<HTMLTableSectionElement>(null);
  const previousDraft = useRef<{ id: string; selection: number } | null>(null);
  const workspace = useRef<HTMLDivElement>(null);
  const previewHeading = useRef<HTMLHeadingElement>(null);
  const applyButton = useRef<HTMLButtonElement>(null);
  const retryButton = useRef<HTMLButtonElement>(null);
  const revealButton = useRef<HTMLButtonElement>(null);
  const confirmedView = useRef<typeof view | null>(null);
  const [ruleOpen, setRuleOpen] = useState(true);
  const [focusField, setFocusField] = useState<string | null>(null);
  useLayoutEffect(() => {
    if (!focusField) return;
    workspace.current?.querySelector<HTMLElement>('#' + CSS.escape(focusField))?.focus();
    setFocusField(null);
  }, [focusField, ruleOpen, advanced]);
  useLayoutEffect(() => {
    const previous = confirmedView.current;
    if (applying || !previous) return;
    confirmedView.current = null;
    const active = document.activeElement;
    const apply = applyButton.current;
    if (active !== document.body && active !== apply) return;
    const target = previous === view && apply && !apply.disabled
      ? apply
      : revealButton.current ?? retryButton.current ?? previewHeading.current;
    target?.focus();
  }, [applying, view]);
  const mixed = excluded.size > 0 && excluded.size < selection.files.length;
  useLayoutEffect(() => {
    if (includeAll.current) includeAll.current.indeterminate = mixed;
  }, [mixed]);
  useLayoutEffect(() => {
    if (draft) {
      previousDraft.current = { id: draft.fileId, selection: selection.revision };
      return;
    }
    const previous = previousDraft.current;
    if (!previous) return;
    previousDraft.current = null;
    const row = previous.selection === selection.revision
      ? table.current?.querySelector('[data-file-id="' + CSS.escape(previous.id) + '"]')
      : null;
    const control = row?.querySelector<HTMLElement>('[data-edit-name]') ??
      row?.querySelector<HTMLElement>('input[type="checkbox"]') ?? includeAll.current;
    if (control) control.focus();
    else onFocusSelect();
  }, [draft, selection.revision, onFocusSelect]);
  const errors = view.status === 'invalid' ? view.errors : [];
  const advancedError = (field: string) => rule.mode === 'episode' && (field === 'pattern' || field === 'template');
  const hasHiddenError = errors.some(({ field }) => !ruleOpen || (!advanced && advancedError(field)));
  function revealError() {
    const fields = workspace.current?.querySelectorAll<HTMLInputElement>('#rule-panel input[aria-invalid="true"]');
    const first = Array.from(fields ?? []).find(({ id }) => !ruleOpen || (!advanced && advancedError(id)));
    if (!first) return;
    setRuleOpen(true);
    if (advancedError(first.id)) onAdvanced(true);
    setFocusField(first.id);
  }
  const needsDistinctNames = rows.some(({ reason }) => reason === 'No se pudo verificar que los destinos propuestos sean distintos.');
  const count = (status: RowStatus) => rows.filter((row) => row.status === status).length;
  const summary = applying ? 'Comprobando y aplicando el lote…' :
    view.status === 'loading' ? 'Calculando vista previa…' :
    view.status === 'rejected' ? 'Vista previa descartada' :
    view.status === 'invalid' ? 'Corrige la regla para ver la vista previa' :
    view.status === 'failed' || view.status === 'folderFailure' ? 'Vista previa no disponible' :
    [
      count('ready') + ' listos',
      count('unchanged') + ' sin cambios',
      count('excluded') + ' excluidos',
      count('conflict') + ' con conflicto',
      count('error') + ' con error',
    ].join(' · ');
  const Arrow = sort.direction === 'asc' ? ArrowUp : ArrowDown;
  const retry = view.status === 'failed' || view.status === 'rejected' ||
    (view.status === 'folderFailure' && view.action === 'retry') ||
    (view.status === 'ready' && rows.some((row) => row.retryable && !excluded.has(row.fileId)));
  const draftRow = draft ? checkedDraft(screen, draft) : undefined;
  const editorRow = draft ? byId.get(draft.fileId) : undefined;
  const draftMessage = view.status === 'failed' ? view.message : view.status === 'folderFailure' ? view.reason :
    draftRow?.nameEdit?.saveReason ?? editorRow?.reason ?? null;

  return (
    <>
      <div ref={workspace} className={ruleOpen ? 'editor' : 'editor editor-wide'} inert={applying}>
        <section className="panel preview" aria-labelledby="preview-title">
          <header className="panel-heading">
            <h1 ref={previewHeading} tabIndex={-1} id="preview-title"><Eye size={22} aria-hidden="true" />Vista previa</h1>
            <button className="select rule-toggle" type="button" aria-expanded={ruleOpen} aria-controls="rule-panel"
              onClick={() => setRuleOpen(!ruleOpen)}>
              <PanelRight size={16} aria-hidden="true" />{ruleOpen ? 'Plegar regla' : 'Mostrar regla'}
            </button>
          </header>
          {(view.status === 'failed' || view.status === 'folderFailure') && <div className="preview-message">
            <Notice tone="error">{view.status === 'failed' ? view.message : view.reason}</Notice>
          </div>}
          {hasHiddenError && <div className="preview-message"><Notice tone="error" announce={false}>
            Hay un campo por corregir en la regla. <button ref={revealButton} type="button" onClick={revealError}>Ir al campo con error</button>
          </Notice></div>}
          <div className="table-scroll" tabIndex={0} role="region" aria-label="Archivos seleccionados y nombres propuestos">
            <table>
              <thead>
                <tr>
                  <th scope="col" className="check-cell">
                    <label className="include-all">
                      <input type="checkbox" ref={includeAll} checked={excluded.size === 0 && selection.files.length > 0}
                        aria-label="Incluir todos los archivos" aria-checked={mixed ? 'mixed' : undefined}
                        disabled={selection.files.length === 0} onChange={onToggleAll} />
                      Incluir
                    </label>
                  </th>
                  {columns.map(({ key, label }) => (
                    <th key={key} scope="col" aria-sort={sort.column === key ? (sort.direction === 'asc' ? 'ascending' : 'descending') : undefined}>
                      <button className="sort-button" onClick={() => onSort(key)}>
                        {label}{sort.column === key && <Arrow size={13} aria-hidden="true" />}
                      </button>
                    </th>
                  ))}
                  <th scope="col">Nombre propuesto</th>
                  <th scope="col">Estado</th>
                </tr>
              </thead>
              <tbody ref={table}>
                {orderedIds.map((id) => {
                  const file = files.get(id);
                  if (!file) return null;
                  const row = byId.get(id);
                  const include = !excluded.has(id);
                  return (
                    <tr key={selection.revision + ':' + id} data-file-id={id}>
                      <td className="check-cell">
                        <input type="checkbox" checked={include} aria-label={'Incluir ' + file.name} onChange={() => onToggleFile(id)} />
                      </td>
                      <td className="mono current">{file.name}</td>
                      <td className="muted">{file.kind}</td>
                      <td className="muted size">{formatSize(file.size)}</td>
                      <td>
                        {row?.proposedName ? <span className="candidate mono">{row.proposedName}</span> : <span className="muted">—</span>}
                        {include && (row?.nameEdit || Object.hasOwn(manualNames, id)) && (
                          <div className="name-row-actions">
                            {row?.nameEdit && <button type="button" data-edit-name onClick={() => onOpenName(id)}
                              aria-label={'Editar nombre de ' + file.name}>Editar nombre</button>}
                            {Object.hasOwn(manualNames, id) && <>
                              <span className="muted">Manual</span>
                              <button type="button" onClick={() => onRestoreName(id)} aria-label={'Restaurar nombre automático de ' + file.name}>
                                Restaurar automático
                              </button>
                            </>}
                          </div>
                        )}
                      </td>
                      <td><StatusCell status={include ? row?.status ?? null : 'excluded'} reason={row?.reason} /></td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </section>
        <RulePanel rule={rule} errors={errors} advanced={advanced} hidden={!ruleOpen} onAdvanced={onAdvanced} onMode={onMode} onEdit={onEdit} />
      </div>
      <footer className="panel summary">
        <div>
          <span role="status">{summary}</span>
          {needsDistinctNames && (
            <p className="muted">{rule.mode === 'numbering'
              ? 'Añade una parte que distinga los nombres, como el contador {n}.'
              : 'Conserva una parte distinta del nombre actual en cada nombre propuesto.'}</p>
          )}
        </div>
        <div className="batch-actions">
          {!draft && (retry || (view.status === 'ready' && !view.confirmationId)) &&
            <button ref={retryButton} className="select" disabled={applying} onClick={onRetry}>
              <RotateCw size={16} aria-hidden="true" />
              {retry && view.status !== 'rejected' ? 'Reintentar' : 'Recalcular'}
            </button>}
          <button className="select" onClick={onReject} disabled={!!draft || applying || picking || view.status === 'rejected'}><X size={16} aria-hidden="true" />Rechazar</button>
          <button ref={applyButton} className="select primary" onClick={() => {
            if (document.activeElement === applyButton.current) confirmedView.current = view;
            onApply();
          }}
            disabled={!!draft || applying || picking || view.status !== 'ready' || !view.confirmationId || !count('ready')}>
            <Check size={17} aria-hidden="true" />
            {count('ready') ? `Aceptar y renombrar ${count('ready')} ${count('ready') === 1 ? 'archivo' : 'archivos'}` : 'Aceptar y renombrar'}
          </button>
        </div>
      </footer>
      {draft && <NameEditor draft={draft} fileName={files.get(draft.fileId)?.name ?? ''}
        message={draftMessage} pending={view.status === 'loading'} canSave={draftRow?.nameEdit?.canSave === true}
        canRetry={view.status === 'failed' || (view.status === 'folderFailure' && view.action === 'retry') || editorRow?.retryable === true}
        onEdit={onEditName} onSave={onSaveName} onCancel={onCancelName} onRetry={onRetry} />}
    </>
  );
}
