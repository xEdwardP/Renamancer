import { FilePlus2, ListRestart } from 'lucide-react';
import { useCallback, useEffect, useRef } from 'react';
import { useStore } from 'zustand';
import { desktopApi } from './api/desktop';
import { Home } from './features/inicio/Home';
import { Editor } from './features/edicion/Editor';
import { BatchResult } from './features/resultado/BatchResult';
import { Recovery } from './features/recuperacion/Recovery';
import { createPreviewStore } from './store/preview';
import { Notice } from './components/Notice';

type Store = ReturnType<typeof createPreviewStore>;
const desktopStore = createPreviewStore(desktopApi);

export function App({ store = desktopStore }: { store?: Store }) {
  const {
    screen, mode, forms, sort, excludedIds, manualNames, draft, picking, notice, reviewNotice, uncertainNotice, advanced,
    pickFiles, clearNotice, edit, setMode, setAdvanced, sortBy, toggleFile, toggleAll, retry,
    openNameEditor, editName, saveName, cancelName, restoreName,
    applying, checkingRecovery, recovery, report, cleanupIssue, partialWithoutJournal,
    apply, reject, consultRecovery, resolveRecovery, goHome,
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
      {uncertainNotice && <Notice key={uncertainNotice.key} tone={uncertainNotice.tone}>{uncertainNotice.message}</Notice>}
      {reviewNotice && <Notice key={reviewNotice.key} tone={reviewNotice.tone}>{reviewNotice.message}</Notice>}
      {notice && <Notice key={notice.key} tone={notice.tone} onClose={clearNotice}>{notice.message}</Notice>}
      {recovery ? <Recovery recovery={recovery} previousReport={report} cleanupIssue={cleanupIssue} busy={checkingRecovery || applying}
          onCheck={consultRecovery} onResolve={resolveRecovery} />
        : report ? <BatchResult report={report} cleanupIssue={cleanupIssue} checking={checkingRecovery}
          partialWithoutJournal={partialWithoutJournal} onHome={goHome} onRecover={consultRecovery} />
        : checkingRecovery ? <Notice tone="info">Comprobando el diario…</Notice>
        : screen.kind === 'inicio' ? <Home select={select} /> : (
        <Editor key={screen.selection.revision} screen={screen} rule={forms[mode]} sort={sort} excludedIds={excludedIds}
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
