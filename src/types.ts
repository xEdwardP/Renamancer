export type Mode = 'episode' | 'regex' | 'numbering' | 'text';

export type Extension = { kind: 'keep' | 'remove' } | { kind: 'change'; value: string };

export type Rule =
  | { mode: 'episode'; season: string; digits: string; pattern: string; template: string; extension: Extension }
  | { mode: 'regex'; pattern: string; replacement: string; ignoreCase: boolean; extension: Extension }
  | { mode: 'numbering'; start: string; step: string; width: string; template: string; extension: Extension }
  | { mode: 'text'; search: string; replacement: string; prefix: string; suffix: string; capitalization: 'keep' | 'upper' | 'lower'; extension: Extension };

export type FileEntry = { id: string; name: string; size: number; kind: string };
export type Selection = { revision: number; files: FileEntry[] };
export type PickResult =
  | { status: 'cancelled' }
  | { status: 'busy' }
  | { status: 'rejected'; reason: string }
  | { status: 'replaced'; selection: Selection };

export type SortColumn = 'name' | 'type' | 'size';
export type Sort = { column: SortColumn; direction: 'asc' | 'desc' };
export type Revision = { selectionRevision: number; editRevision: number };
export type ManualName = { fileId: string; base: string };
export type PreviewRequest = Revision & {
  config: Rule;
  sort: Sort;
  excludedIds: string[];
  manualNames?: ManualName[];
  draftFileId?: string;
};

export type RowStatus = 'ready' | 'unchanged' | 'excluded' | 'conflict' | 'error';
export type NameEdit = {
  base: string;
  extension: string;
  source: 'manual' | 'automatic' | 'noMatch' | 'generationError' | 'profileUnavailable';
  canSave: boolean;
  saveReason: string | null;
};
export type PreviewRow = {
  fileId: string;
  status: RowStatus | null;
  proposedName: string | null;
  reason: string | null;
  nameEdit: NameEdit | null;
  retryable: boolean;
};
export type Field = 'season' | 'digits' | 'pattern' | 'template' | 'start' | 'step' | 'width' | 'extension';
export type FieldError = { field: Field; message: string };
export type Preview =
  | { status: 'ready'; rows: PreviewRow[]; confirmationId?: string | null }
  | { status: 'invalid'; rows: PreviewRow[]; errors: FieldError[] }
  | { status: 'folderFailure'; rows: PreviewRow[]; action: 'retry' | 'reselect'; reason: string }
  | { status: 'busy'; operation: string }
  | { status: 'stale' };

export type ReportRow = {
  originalName: string;
  proposedName: string | null;
  currentName: string | null;
  expectedName: string | null;
  status: 'applied' | 'restored' | 'failedWithoutMove' | 'unchangedAfterInterruption' | 'notAttempted' | 'omitted' | 'pending';
  reason: string | null;
};

export type BatchReport = {
  lotId: string | null;
  batchStatus: 'preparationFailed' | 'applied' | 'reverted' | 'kept' | 'pending';
  incident: {
    phase: 'preparation' | 'forward' | 'reverse' | 'journal' | 'verification' | 'cleanup';
    message: string;
  } | null;
  rows: ReportRow[];
};

export type RecoveryRequest = { lotId: string; observedPosition?: string; recoveryToken?: string };
export type NoticeTone = 'success' | 'info' | 'warning' | 'error';
export type ScreenNotice = { key: string; tone: NoticeTone; message: string };
export type RecoveryState =
  | { status: 'noPending'; closedReport: BatchReport | null }
  | { status: 'busy' }
  | { status: 'unreadable'; reason: string }
  | { status: 'cleanupPending'; lotId: string; reason: string; report: BatchReport | null }
  | ({ status: 'pending'; report: BatchReport; canKeep: boolean; canRevert: boolean } & Required<RecoveryRequest>);

export type BatchResponse =
  | { status: 'previewChanged'; preview: Revision & Preview }
  | { status: 'staleConfirmation' | 'busy' | 'rejected' }
  | { status: 'recoveryRequired' | 'recoveryChanged'; recovery: RecoveryState }
  | { status: 'result'; report: BatchReport; cleanupIssue: string | null };

export interface Api {
  pickFiles(): Promise<PickResult>;
  notifyRevision(request: Revision): Promise<void | { status: 'accepted' | 'stale' | 'busy' }>;
  preview(request: PreviewRequest): Promise<Revision & Preview>;
  apply(request: Revision & { confirmationId: string }): Promise<BatchResponse>;
  reject(request: Revision): Promise<BatchResponse>;
  checkRecovery(): Promise<RecoveryState>;
  revert(request: RecoveryRequest): Promise<BatchResponse>;
  keep(request: RecoveryRequest): Promise<BatchResponse>;
}
