import { createStore } from 'zustand/vanilla';
import type { Api, BatchReport, BatchResponse, Mode, Preview, PreviewRow, RecoveryState, Revision, Rule, ScreenNotice, Selection, Sort, SortColumn } from '../types.ts';

const defaultForms: Record<Mode, Rule> = {
  episode: { mode: 'episode', season: '1', digits: '2', pattern: '([0-9]+)[^0-9]*$', template: 'S{temporada}E{episodio}{ext}', extension: { kind: 'keep' } },
  regex: { mode: 'regex', pattern: '', replacement: '', ignoreCase: false, extension: { kind: 'keep' } },
  numbering: { mode: 'numbering', start: '1', step: '1', width: '2', template: '{n}', extension: { kind: 'keep' } },
  text: { mode: 'text', search: '', replacement: '', prefix: '', suffix: '', capitalization: 'keep', extension: { kind: 'keep' } },
};

type View = { status: 'loading' | 'rejected' } | { status: 'failed'; message: string } | (Revision & Exclude<Preview, { status: 'stale' | 'busy' }>);

export type EditorScreen = { kind: 'edicion'; selection: Selection; orderedIds: string[]; view: View };
type Screen = { kind: 'inicio' } | EditorScreen;

export type NameDraft = {
  fileId: string;
  base: string;
  initialBase: string;
  extension: string;
  fallback: boolean;
  revision: Revision | null;
};

function usesDraft(draft: NameDraft) {
  return draft.fallback || draft.base !== draft.initialBase;
}

export function checkedDraft(screen: EditorScreen, draft: NameDraft): PreviewRow | undefined {
  const { view } = screen;
  return draft.revision && 'rows' in view &&
    draft.revision.selectionRevision === view.selectionRevision &&
    draft.revision.editRevision === view.editRevision
    ? view.rows.find(({ fileId }) => fileId === draft.fileId)
    : undefined;
}

type PreviewState = {
  screen: Screen;
  mode: Mode;
  forms: Record<Mode, Rule>;
  sort: Sort;
  excludedIds: string[];
  manualNames: Record<string, string>;
  draft: NameDraft | null;
  picking: boolean;
  notice: ScreenNotice | null;
  reviewNotice: ScreenNotice | null;
  uncertainNotice: ScreenNotice | null;
  advanced: boolean;
  applying: boolean;
  checkingRecovery: boolean;
  recovery: RecoveryState | null;
  report: BatchReport | null;
  cleanupIssue: string | null;
  partialWithoutJournal: boolean;
  clearNotice(): void;
  setAdvanced(advanced: boolean): void;
  pickFiles(): Promise<void>;
  setMode(mode: Mode): void;
  edit(rule: Rule): void;
  sortBy(column: SortColumn): void;
  toggleFile(id: string): void;
  toggleAll(): void;
  openNameEditor(id: string): void;
  editName(base: string): void;
  saveName(): void;
  cancelName(): void;
  restoreName(id: string): void;
  retry(): void;
  apply(): Promise<void>;
  reject(): Promise<void>;
  consultRecovery(): Promise<void>;
  resolveRecovery(keep: boolean): Promise<void>;
  goHome(): void;
};

export function createPreviewStore(api: Api, debounce = 140) {
  return createStore<PreviewState>((set, get) => {
    let editRevision = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let pendingAction = 0;
    let revalidation = 0;
    let uncertainAttempt = 0;
    let lostAttempt: { lotId: string | null } | null = null;
    const occupied: ScreenNotice = { key: 'busy', tone: 'info', message: 'Hay otra operación en curso.' };

    const locked = () => {
      const { applying, checkingRecovery, recovery, report } = get();
      return applying || checkingRecovery || !!recovery || !!report;
    };

    function home() {
      clearTimeout(timer);
      ++editRevision;
      set({ screen: { kind: 'inicio' }, excludedIds: [], manualNames: {}, draft: null, report: null, recovery: null,
        reviewNotice: null, cleanupIssue: null, partialWithoutJournal: false, notice: null });
    }

    function recoveryState(recovery: RecoveryState) {
      const { report, recovery: previous } = get();
      const observed = recovery.status === 'noPending' ? recovery.closedReport :
        recovery.status === 'cleanupPending' ? recovery.report : null;
      const expected = lostAttempt?.lotId ?? (lostAttempt ? null :
        report?.lotId ?? (previous && 'lotId' in previous ? previous.lotId : null));
      const confirmed = observed && expected && observed.lotId === expected ? observed : null;
      if (confirmed && lostAttempt) {
        lostAttempt = null;
        set({ uncertainNotice: null });
      }
      if (recovery.status === 'noPending') {
        if (lostAttempt && report?.batchStatus === 'pending') {
          home();
          return;
        }
        set({ recovery: null, cleanupIssue: null, report: confirmed ?? report,
          partialWithoutJournal: !confirmed && report?.batchStatus === 'pending' });
        return;
      }
      const otherLot = 'lotId' in recovery && !!report?.lotId && report.lotId !== recovery.lotId;
      if (recovery.status === 'pending') {
        set({ recovery, report: recovery.report, cleanupIssue: null });
      } else if (recovery.status === 'cleanupPending') {
        set({ recovery, report: recovery.report ?? (otherLot ? null : report), cleanupIssue: null });
      } else {
        set({ recovery });
      }
    }

    function batchReply(response: BatchResponse) {
      if (response.status === 'result') {
        home();
        if (lostAttempt?.lotId && lostAttempt.lotId === response.report.lotId && response.report.batchStatus !== 'pending') {
          lostAttempt = null;
          set({ uncertainNotice: null });
        }
        set({ report: response.report, cleanupIssue: response.cleanupIssue });
      }
      if (response.status === 'recoveryRequired' || response.status === 'recoveryChanged') {
        if (response.status === 'recoveryRequired') home();
        recoveryState(response.recovery);
      }
      if (response.status === 'busy') set({ notice: occupied });
    }

    async function checkJournal() {
      try { recoveryState(await api.checkRecovery()); }
      catch { recoveryState({ status: 'unreadable', reason: 'No se pudo consultar el diario.' }); }
    }

    function markUncertain(lotId: string | null) {
      if (!lostAttempt) {
        lostAttempt = { lotId };
        set({ uncertainNotice: { key: 'uncertain-' + ++uncertainAttempt, tone: 'warning',
          message: 'No se pudo confirmar el resultado. Comprueba los archivos antes de iniciar otro lote.' } });
      }
    }

    function schedule(selection: Selection) {
      const { screen, mode, forms, sort, excludedIds, manualNames, draft } = get();
      const revision = { selectionRevision: selection.revision, editRevision: ++editRevision };
      const activeDraft = draft && usesDraft(draft) ? draft : null;
      const names = activeDraft ? { ...manualNames, [activeDraft.fileId]: activeDraft.base } : manualNames;
      const corrections = Object.entries(names).map(([fileId, base]) => ({ fileId, base }));
      const orderedIds = screen.kind === 'edicion' && screen.selection.revision === selection.revision
        ? screen.orderedIds
        : selection.files.map(({ id }) => id);
      const current = () => {
        const active = get().screen;
        return active.kind === 'edicion' && active.selection.revision === selection.revision && editRevision === revision.editRevision;
      };

      clearTimeout(timer);
      set({
        screen: { kind: 'edicion', selection, orderedIds, view: { status: 'loading' } },
        draft: draft ? { ...draft, revision } : null,
        reviewNotice: null,
      });
      // The request also advances the revision if IPC delivers it before the notice.
      void api.notifyRevision(revision).catch(() => {});

      timer = setTimeout(async () => {
        try {
          const response = await api.preview({
            ...revision, config: forms[mode], sort, excludedIds,
            manualNames: corrections,
            draftFileId: activeDraft?.fileId,
          });
          if (!current() || response.selectionRevision !== revision.selectionRevision ||
              response.editRevision !== revision.editRevision || response.status === 'stale') return;
          if (response.status === 'busy') {
            set({ screen: { kind: 'edicion', selection, orderedIds, view: { status: 'failed', message: 'Hay otra operación en curso.' } } });
            return;
          }
          set({
            screen: { kind: 'edicion', selection, orderedIds: response.rows.map(({ fileId }) => fileId), view: response },
          });
        } catch (error) {
          if (current()) {
            const message = typeof error === 'string' ? error : 'No se pudo calcular la vista previa.';
            set({ screen: { kind: 'edicion', selection, orderedIds, view: { status: 'failed', message } } });
          }
        }
      }, debounce);
    }

    function recalculate() {
      const { screen } = get();
      if (!locked() && screen.kind === 'edicion') schedule(screen.selection);
    }

    return {
      screen: { kind: 'inicio' },
      mode: 'episode',
      forms: defaultForms,
      sort: { column: 'name', direction: 'asc' },
      excludedIds: [],
      manualNames: {},
      draft: null,
      advanced: false,
      picking: false,
      applying: false,
      checkingRecovery: false,
      recovery: null,
      report: null,
      notice: null,
      reviewNotice: null,
      uncertainNotice: null,
      cleanupIssue: null,
      partialWithoutJournal: false,
      clearNotice: () => set({ notice: null }),
      setAdvanced: (advanced) => { if (!locked()) set({ advanced }); },
      async pickFiles() {
        if (locked() || get().picking || get().draft) return;
        set({ picking: true, notice: null });
        try {
          const result = await api.pickFiles();
          if (result.status === 'replaced') {
            editRevision = 0;
            lostAttempt = null;
            set({ excludedIds: [], manualNames: {}, draft: null, uncertainNotice: null });
            schedule(result.selection);
          }
          if (result.status === 'rejected') set({ notice: { key: 'selection-rejected', tone: 'error', message: result.reason } });
          if (result.status === 'busy') set({ notice: occupied });
        } catch (error) {
          set({ notice: { key: 'picker-failed', tone: 'error', message: typeof error === 'string' ? error : 'No se pudo abrir el selector de archivos.' } });
        } finally {
          set({ picking: false });
        }
      },
      setMode(mode) {
        if (locked() || mode === get().mode || get().draft) return;
        set({ mode });
        recalculate();
      },
      edit(rule) {
        if (locked() || get().draft) return;
        set(({ forms }) => ({ forms: { ...forms, [rule.mode]: rule } }));
        recalculate();
      },
      sortBy(column) {
        if (locked() || get().draft) return;
        const { sort } = get();
        set({ sort: { column, direction: column === sort.column && sort.direction === 'asc' ? 'desc' : 'asc' } });
        recalculate();
      },
      toggleFile(id) {
        const { excludedIds, draft, screen } = get();
        if (locked() || draft || screen.kind !== 'edicion' || !screen.selection.files.some((file) => file.id === id)) return;
        set({ excludedIds: excludedIds.includes(id) ? excludedIds.filter((item) => item !== id) : [...excludedIds, id] });
        recalculate();
      },
      toggleAll() {
        const { draft, excludedIds, screen } = get();
        if (locked() || draft || screen.kind !== 'edicion' || screen.selection.files.length === 0) return;
        set({ excludedIds: excludedIds.length === 0 ? screen.selection.files.map(({ id }) => id) : [] });
        recalculate();
      },
      openNameEditor(id) {
        const { screen, draft, picking, excludedIds } = get();
        if (locked() || draft || picking || screen.kind !== 'edicion' || screen.view.status !== 'ready' || excludedIds.includes(id)) return;
        const info = screen.view.rows.find(({ fileId }) => fileId === id)?.nameEdit;
        if (!info) return;
        const fallback = info.source === 'generationError';
        set({ draft: { fileId: id, base: info.base, initialBase: info.base, extension: info.extension, fallback, revision: null } });
        if (fallback) recalculate();
      },
      editName(base) {
        const { draft } = get();
        if (locked() || !draft || draft.base === base) return;
        set({ draft: { ...draft, base, revision: null } });
        recalculate();
      },
      saveName() {
        const { screen, draft, manualNames } = get();
        if (locked() || !draft || !usesDraft(draft) || screen.kind !== 'edicion' || !checkedDraft(screen, draft)?.nameEdit?.canSave) return;
        set({ draft: null, manualNames: { ...manualNames, [draft.fileId]: draft.base } });
        recalculate();
      },
      cancelName() {
        const { draft } = get();
        if (locked() || !draft) return;
        set({ draft: null });
        if (draft.revision) recalculate();
      },
      restoreName(id) {
        const { draft, manualNames } = get();
        if (locked() || draft || !Object.hasOwn(manualNames, id)) return;
        const next = { ...manualNames };
        delete next[id];
        set({ manualNames: next });
        recalculate();
      },
      retry: recalculate,
      async apply() {
        const { screen, draft, picking } = get();
        if (locked() || draft || picking || screen.kind !== 'edicion' || screen.view.status !== 'ready' || !screen.view.confirmationId) return;
        const { selectionRevision, editRevision: revision, confirmationId } = screen.view;
        const attempt = ++pendingAction;
        set({ applying: true, notice: null });
        try {
          const response = await api.apply({ selectionRevision, editRevision: revision, confirmationId });
          if (attempt !== pendingAction || get().screen !== screen) return;
          if (response.status === 'previewChanged' && 'rows' in response.preview &&
              response.preview.selectionRevision === selectionRevision && response.preview.editRevision === revision) {
            const preview = response.preview;
            set({ screen: { ...screen, orderedIds: preview.rows.map((row) => row.fileId), view: preview },
              reviewNotice: { key: 'preview-' + ++revalidation, tone: 'warning', message: 'La vista previa cambió. Revísala antes de confirmar de nuevo.' } });
          } else if (response.status === 'staleConfirmation') {
            set({ screen: { ...screen, view: { ...screen.view, confirmationId: null } },
              reviewNotice: { key: 'confirmation-expired', tone: 'warning', message: 'La confirmación venció. Vuelve a calcular la vista previa.' } });
          } else {
            batchReply(response);
          }
        } catch {
          if (attempt !== pendingAction) return;
          home();
          markUncertain(null);
          await checkJournal();
        } finally {
          if (attempt === pendingAction) set({ applying: false });
        }
      },
      async reject() {
        const { screen, draft, picking } = get();
        if (locked() || draft || picking || screen.kind !== 'edicion' || screen.view.status === 'rejected') return;
        const revision = { selectionRevision: screen.selection.revision, editRevision };
        clearTimeout(timer);
        const ignored = ++editRevision;
        set({ screen: { ...screen, view: { status: 'rejected' } } });
        try {
          const response = await api.reject(revision);
          if (editRevision !== ignored || get().screen.kind !== 'edicion') return;
          if (response.status === 'busy') {
            const view = screen.view.status === 'loading' ? { status: 'rejected' as const } : screen.view;
            set({ screen: { ...screen, view }, notice: occupied });
          } else if (response.status === 'rejected') {
            set({ reviewNotice: null });
          }
        } catch {
          if (editRevision === ignored) set({ notice: {key: 'reject-failed', tone: 'error', message: 'No se pudo confirmar el rechazo. Vuelve a calcular la vista previa.'} });
        }
      },
      async consultRecovery() {
        if (get().applying || get().checkingRecovery || get().picking) return;
        set({ checkingRecovery: true });
        try { await checkJournal(); }
        finally { set({ checkingRecovery: false }); }
      },
      async resolveRecovery(keep) {
        const { recovery, applying, checkingRecovery } = get();
        if (applying || checkingRecovery || recovery?.status !== 'pending' || !(keep ? recovery.canKeep : recovery.canRevert)) return;
        set({ applying: true, notice: null });
        try {
          const response = keep
            ? await api.keep({ lotId: recovery.lotId, observedPosition: recovery.observedPosition, recoveryToken: recovery.recoveryToken })
            : await api.revert({ lotId: recovery.lotId });
          if (response.status === 'busy') recoveryState({ status: 'busy' });
          else batchReply(response);
        } catch {
          markUncertain(recovery.lotId);
          await checkJournal();
        } finally { set({ applying: false }); }
      },
      goHome: home,
    };
  });
}
