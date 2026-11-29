import { FilePlus2, ListRestart, X } from 'lucide-react';
import { useCallback, useEffect, useRef } from 'react';
import { useStore } from 'zustand';
import { desktopApi } from './api/desktop';
import { Home } from './features/inicio/Home';
import { Editor } from './features/edicion/Editor';
import { BatchResult } from './features/resultado/BatchResult';
import { Recovery } from './features/recuperacion/Recovery';
import { createPreviewStore } from './store/preview';

type Store = ReturnType<typeof createPreviewStore>;
const desktopStore = createPreviewStore(desktopApi);

export function App({ store = desktopStore }: { store?: Store }) {
  const {
    screen, mode, forms, sort, excludedIds, manualNames, draft, picking, notice, advanced,
    pickFiles, clearNotice, edit, setMode, setAdvanced, sortBy, toggleFile, toggleAll, retry,
    openNameEditor, editName, saveName, cancelName, restoreName,
    applying, checkingRecovery, recovery, report, apply, reject, consultRecovery, resolveRecovery, goHome,
  } = useStore(store);
  useEffect(() => { void store.getState().consultRecovery(); }, [store]);
  const selectRef = useRef<HTMLButtonElement>(null);
  const focusSelect = useCallback(() => selectRef.current?.focus(), []);
  const count = screen.kind === 'edicion' ? screen.selection.files.length : 0;
  const select = (
    <button ref={selectRef} className={screen.kind === 'inicio' ? 'select primary' : 'select'} disabled={picking || applying || checkingRecovery} onClick={pickFiles}>
      <FilePlus2 size={19} aria-hidden="true" />
      {picking ? 'Abriendo selector…' : 'Seleccionar archivos'}
    </button>
  );

  return (
    <main className="shell">
      <header className="brand"><span className="brand-icon"><ListRestart size={20} aria-hidden="true" /></span>Renamancer</header>
      {!recovery && !report && screen.kind === 'edicion' && (
        <div className="panel toolbar">{select}<p><strong>{count}</strong> {count === 1 ? 'archivo seleccionado' : 'archivos seleccionados'}</p></div>
      )}
      {notice && (
        <div className="notice" role="alert">
          {notice}<button aria-label="Cerrar aviso" onClick={clearNotice}><X size={18} aria-hidden="true" /></button>
        </div>
      )}
      {recovery ? <Recovery recovery={recovery} busy={checkingRecovery || applying} onCheck={consultRecovery} onResolve={resolveRecovery} />
        : checkingRecovery ? <p className="panel batch-panel" role="status">Comprobando el diario…</p>
        : report ? <BatchResult report={report} onHome={goHome} onRecover={consultRecovery} />
        : screen.kind === 'inicio' ? <Home select={select} /> : (
        <Editor screen={screen} rule={forms[mode]} sort={sort} excludedIds={excludedIds}
          manualNames={manualNames} draft={draft} advanced={advanced} onFocusSelect={focusSelect}
          onAdvanced={setAdvanced} onMode={setMode} onEdit={edit} onSort={sortBy}
          onToggleFile={toggleFile} onToggleAll={toggleAll} onOpenName={openNameEditor}
          onEditName={editName} onSaveName={saveName} onCancelName={cancelName}
          onRestoreName={restoreName} onRetry={retry} applying={applying}
          picking={picking} onApply={apply} onReject={reject} />
      )}
    </main>
  );
}
