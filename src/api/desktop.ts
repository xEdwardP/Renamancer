import { invoke } from '@tauri-apps/api/core';
import type { Api } from '../types';

export const desktopApi: Api = {
  pickFiles: () => invoke('pick_files'),
  notifyRevision: (request) => invoke('notify_preview_revision', { request }),
  preview: (request) => invoke('generate_preview', { request }),
  apply: (request) => invoke('apply_batch', { request }),
  reject: (request) => invoke('reject_preview', { request }),
  checkRecovery: () => invoke('check_pending_batch'),
  revert: (request) => invoke('revert_pending_batch', { request }),
  keep: (request) => invoke('keep_pending_batch', { request }),
};
