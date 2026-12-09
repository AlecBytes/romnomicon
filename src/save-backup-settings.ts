import { ChangeDetectorRef, Component, EventEmitter, OnInit, Output, inject } from '@angular/core';
import { Backend } from './backend/backend';
import {
  DEFAULT_RETENTION, MAX_RETENTION_DAYS, MAX_RETENTION_VERSIONS, MIN_RETENTION_VERSIONS,
  type CleanupReason, type RetentionPolicy, type SaveCleanupPreview, type SaveCleanupProgress, type SaveCleanupReport,
  type SaveIntegrityProgress, type SaveIntegrityReport, type SaveStorageReport,
} from './backend/save-automation';
import { formatSize } from './backend/save-backup';
import { formatCardTime } from './cards-shared';
import { errorMessage } from './ui-shared';

/** The retention form as typed: numbers stay text until they validate. */
interface RetentionDraft { keepAll: boolean; versions: string; ageLimit: boolean; days: string; autoCleanup: boolean; }

const reasonLabels: Record<CleanupReason, string> = {
  count: 'Over the version limit', age: 'Older than the age limit', removed: 'Removed from the history earlier',
};

/** Whether `next` would remove anything `current` keeps (only then does automatic cleanup need a new preview). */
export function tighterPolicy(next: Pick<RetentionPolicy, 'maxVersions' | 'maxAgeDays'>, current: Pick<RetentionPolicy, 'maxVersions' | 'maxAgeDays'>) {
  const fewer = next.maxVersions !== null && (current.maxVersions === null || next.maxVersions < current.maxVersions);
  const younger = next.maxAgeDays !== null && (current.maxAgeDays === null || next.maxAgeDays < current.maxAgeDays);
  return fewer || younger;
}

/**
 * Settings > Save backups: the library's retention policy for historical save versions,
 * a reviewed cleanup (preview, then an explicit run), optional automatic cleanup under a
 * previewed policy, storage usage per gamer and a read-only integrity check. Opening the
 * section or saving a policy never removes anything.
 */
@Component({ selector: 'save-backup-settings', templateUrl: './save-backup-settings.html' })
export class SaveBackupSettings implements OnInit {
  private readonly cd = inject(ChangeDetectorRef);
  private readonly backend = inject(Backend);
  /** The running job's label, or '' when it ends; the app keeps navigation while a job runs. */
  @Output() activity = new EventEmitter<string>();

  readonly formatSize = formatSize;
  readonly formatCardTime = formatCardTime;
  readonly minVersions = MIN_RETENTION_VERSIONS;
  readonly maxVersions = MAX_RETENTION_VERSIONS;
  readonly maxDays = MAX_RETENTION_DAYS;

  policy: RetentionPolicy | null = null;
  draft: RetentionDraft = this.toDraft(DEFAULT_RETENTION);
  loadError = '';
  busy = '';
  error = '';
  notice = '';

  /** The latest cleanup preview and the dialog's step. */
  preview: SaveCleanupPreview | null = null;
  cleanupStep: 'loading' | 'review' | 'running' | 'report' | 'failed' = 'review';
  cleanupProgress: SaveCleanupProgress | null = null;
  cleanupReport: SaveCleanupReport | null = null;
  cleanupError = '';

  storage: SaveStorageReport | null = null;
  storageError = '';
  integrityProgress: SaveIntegrityProgress | null = null;
  integrity: SaveIntegrityReport | null = null;
  integrityError = '';

  private job: number | null = null;
  private nextJob = 0;
  cancelPending = false;

  get running() { return this.job !== null; }

  ngOnInit() { void this.load(); }

  private toDraft(policy: RetentionPolicy): RetentionDraft {
    return {
      keepAll: policy.maxVersions === null, versions: String(policy.maxVersions ?? DEFAULT_RETENTION.maxVersions),
      ageLimit: policy.maxAgeDays !== null, days: String(policy.maxAgeDays ?? 365), autoCleanup: policy.autoCleanup,
    };
  }

  async load() {
    this.loadError = '';
    try {
      this.policy = await this.backend.call('retention_policy');
      this.draft = this.toDraft(this.policy);
    } catch (error) {
      this.loadError = errorMessage(error);
    }
    await this.loadStorage();
  }

  async loadStorage() {
    this.storageError = '';
    try {
      this.storage = await this.backend.call('save_storage_report');
    } catch (error) {
      this.storage = null;
      this.storageError = errorMessage(error);
    }
    this.cd.markForCheck();
  }

  // ----- Policy draft -----

  private wholeNumber(text: string) {
    return /^\s*\d+\s*$/.test(text) ? Number(text) : NaN;
  }

  get versionsError() {
    if (this.draft.keepAll) return '';
    const value = this.wholeNumber(this.draft.versions);
    return Number.isInteger(value) && value >= MIN_RETENTION_VERSIONS && value <= MAX_RETENTION_VERSIONS
      ? '' : `Enter a whole number from ${MIN_RETENTION_VERSIONS} to ${MAX_RETENTION_VERSIONS}.`;
  }

  get daysError() {
    if (!this.draft.ageLimit) return '';
    const value = this.wholeNumber(this.draft.days);
    return Number.isInteger(value) && value >= 1 && value <= MAX_RETENTION_DAYS ? '' : `Enter a whole number of days from 1 to ${MAX_RETENTION_DAYS}.`;
  }

  /** The draft as a policy, or null while a field is invalid. */
  get draftPolicy(): RetentionPolicy | null {
    if (this.versionsError || this.daysError) return null;
    return {
      maxVersions: this.draft.keepAll ? null : this.wholeNumber(this.draft.versions),
      maxAgeDays: this.draft.ageLimit ? this.wholeNumber(this.draft.days) : null,
      autoCleanup: this.draft.autoCleanup,
    };
  }

  /** The latest preview covers exactly the draft's limits. */
  get previewMatches() {
    const draft = this.draftPolicy;
    return !!draft && !!this.preview && this.preview.policy.maxVersions === draft.maxVersions && this.preview.policy.maxAgeDays === draft.maxAgeDays;
  }

  /** Automatic cleanup can be saved on after a preview of these limits, or when it is already on and nothing gets stricter. */
  get autoCleanupAllowed() {
    const draft = this.draftPolicy;
    if (!draft) return false;
    if (this.previewMatches) return true;
    return !!this.policy?.autoCleanup && !tighterPolicy(draft, this.policy);
  }

  get dirty() {
    const draft = this.draftPolicy;
    const saved = this.policy;
    return !draft || !saved || draft.maxVersions !== saved.maxVersions || draft.maxAgeDays !== saved.maxAgeDays || draft.autoCleanup !== saved.autoCleanup;
  }

  get canSave() {
    return !!this.policy && !!this.draftPolicy && this.dirty && (!this.draft.autoCleanup || this.autoCleanupAllowed) && !this.busy && !this.running;
  }

  /** A plain sentence for the saved policy. */
  policySummary(policy: RetentionPolicy) {
    const versions = policy.maxVersions === null ? 'Every version is kept' : `Up to ${policy.maxVersions} ${policy.maxVersions === 1 ? 'version' : 'versions'} per save are kept`;
    const age = policy.maxAgeDays === null ? '' : `, and versions older than ${policy.maxAgeDays} ${policy.maxAgeDays === 1 ? 'day' : 'days'} are removed`;
    const auto = policy.autoCleanup ? ' Cleanup runs automatically after each complete backup.' : ' Cleanup runs only when you choose Clean up now.';
    return `${versions}${age}.${auto}`;
  }

  setKeepAll(keepAll: boolean) { this.draft.keepAll = keepAll; }

  async save() {
    const policy = this.draftPolicy;
    if (!policy || !this.canSave) return;
    const cleanupToken = policy.autoCleanup && this.previewMatches ? this.preview!.token : null;
    this.busy = 'Saving the policy…';
    this.error = '';
    this.notice = '';
    this.cd.markForCheck();
    try {
      this.policy = await this.backend.call('set_retention_policy', { policy, cleanupToken });
      this.draft = this.toDraft(this.policy);
      this.notice = 'Policy saved. Nothing was removed.';
    } catch (error) {
      this.error = errorMessage(error);
    } finally {
      this.busy = '';
      this.cd.markForCheck();
    }
  }

  // ----- Cleanup -----

  reasonLabel(reason: CleanupReason) { return reasonLabels[reason]; }
  gamerName(id: string) { return this.storage?.gamers.find(gamer => gamer.gamerId === id)?.name ?? 'Unknown gamer'; }

  async openPreview(dialog: HTMLDialogElement) {
    const policy = this.draftPolicy;
    if (!policy || this.busy || this.running) return;
    this.cleanupStep = 'loading';
    this.cleanupReport = null;
    this.cleanupError = '';
    this.cleanupProgress = null;
    this.error = '';
    this.notice = '';
    dialog.showModal();
    this.cd.markForCheck();
    try {
      this.preview = await this.backend.call('preview_save_cleanup', { policy });
      this.cleanupStep = 'review';
    } catch (error) {
      this.cleanupError = errorMessage(error);
      this.cleanupStep = 'failed';
    }
    this.cd.markForCheck();
  }

  async cleanUp() {
    const token = this.preview?.token;
    if (!token || this.running) return;
    const job = this.begin('Cleaning up saved versions…');
    this.cleanupStep = 'running';
    this.cleanupProgress = { phase: 'versions', done: 0, total: 0 };
    try {
      this.cleanupReport = await this.backend.call('run_save_cleanup', {
        token, jobId: job, progress: update => { this.cleanupProgress = update; this.cd.markForCheck(); },
      });
      this.cleanupStep = 'report';
    } catch (error) {
      this.cleanupError = errorMessage(error);
      this.cleanupStep = 'failed';
    } finally {
      this.end(job);
    }
    // A fresh preview of the same limits shows what remains and lets automatic cleanup be saved on.
    const policy = this.preview?.policy;
    if (policy) {
      try { this.preview = await this.backend.call('preview_save_cleanup', { policy }); } catch { this.preview = null; }
    }
    await this.loadStorage();
  }

  /** Esc cannot close the dialog while a job runs. */
  onDialogCancel(event: Event) {
    if (this.running) event.preventDefault();
  }

  // ----- Integrity check -----

  async checkStorage() {
    if (this.running || this.busy) return;
    const job = this.begin('Checking stored saves…');
    this.integrity = null;
    this.integrityError = '';
    this.integrityProgress = { done: 0, total: 0 };
    try {
      this.integrity = await this.backend.call('verify_save_storage', {
        jobId: job, progress: update => { this.integrityProgress = update; this.cd.markForCheck(); },
      });
    } catch (error) {
      this.integrityError = errorMessage(error);
    } finally {
      this.integrityProgress = null;
      this.end(job);
    }
  }

  get checkingStorage() { return this.running && this.integrityProgress !== null; }

  async cancel() {
    const job = this.job;
    if (job === null || this.cancelPending) return;
    this.cancelPending = true;
    try {
      // False means the job is not running (yet or any more); Cancel stays available.
      const accepted = await this.backend.call('cancel_save_maintenance', { jobId: job });
      if (!accepted && this.job === job) this.cancelPending = false;
    } catch (error) {
      this.cancelPending = false;
      this.error = `Could not cancel. ${errorMessage(error)}`;
    }
    this.cd.markForCheck();
  }

  private begin(label: string) {
    const job = ++this.nextJob;
    this.job = job;
    this.cancelPending = false;
    this.activity.emit(label);
    this.cd.markForCheck();
    return job;
  }

  private end(job: number) {
    if (this.job === job) {
      this.job = null;
      this.cancelPending = false;
      this.activity.emit('');
    }
    this.cd.markForCheck();
  }
}
