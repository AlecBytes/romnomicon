import { ChangeDetectorRef, Component, ElementRef, EventEmitter, inject, OnInit, Output, ViewChild } from '@angular/core';
import { Backend, NativePlatform } from './backend/backend';
import type {
  MinuiAction, MinuiApplyProgress, MinuiApplyReport, MinuiBootLogo, MinuiDevice, MinuiImportSummary, MinuiKitStatus, MinuiKitUpdate,
  MinuiPreview, MinuiRowKind,
} from './backend/minui';
import type { CardView } from './cards-shared';
import { errorMessage, formatBytes } from './ui-shared';

export const MINUI_FOLDER_PICKER = 'Choose your MinUI folder';
export const MINUI_LOGO_PICKER = 'Choose boot logo images';

const actionLabels: Record<MinuiAction, { title: string; apply: string }> = {
  install: { title: 'Install or repair MinUI', apply: 'Install' },
  bootLogo: { title: 'Set boot logo', apply: 'Set boot logo' },
  tools: { title: 'Choose enabled tools', apply: 'Apply tool changes' },
  shortcuts: { title: 'Set fast-forward shortcuts', apply: 'Set shortcuts' },
};
const rowLabels: Record<MinuiRowKind, string> = { add: 'Add', keep: 'Keep', replace: 'Replace', rename: 'Rename', note: 'Note' };

/** A registered card the page can work on; unusable cards stay listed with the reason. */
export interface MinuiCardOption { cardId: string; name: string; device: string | null; reason: string | null; }

export function minuiCardOptions(cards: CardView[]): MinuiCardOption[] {
  return cards
    .filter(card => card.registered && card.cardId)
    .map(card => ({
      cardId: card.cardId!,
      name: card.record?.name || card.drive?.label || 'Unnamed card',
      device: card.record?.device ? `${card.record.device.name} ${card.record.device.variant}`.trim() : null,
      reason: card.status === 'connected' ? null : card.status === 'disconnected' ? 'not connected' : 'needs attention on SD Cards',
    }))
    .sort((a, b) => Number(!!a.reason) - Number(!!b.reason) || a.name.localeCompare(b.name));
}

/** The supported device a card's registered device name most likely is. */
export function guessMinuiDevice(devices: MinuiDevice[], name: string | null): string | null {
  const text = (name ?? '').toLowerCase();
  if (!text.includes('miyoo')) return null;
  if (text.includes('flip')) return devices.find(device => device.platform === 'my282')?.id ?? null;
  if (text.includes('plus') || text.includes('mini')) return devices.find(device => device.platform === 'miyoomini')?.id ?? null;
  return null;
}

/**
 * The MinUI page: imports the owner's MinUI release and customizations into the
 * app's kit, and sets up a registered card from it. Every card change is
 * previewed first and written only after the owner applies that preview; the
 * backend owns the plan and refuses it if the card changed.
 */
@Component({ selector: 'minui-page', templateUrl: './minui-page.html' })
export class MinuiPage implements OnInit {
  @Output() activity = new EventEmitter<string>();
  @ViewChild('previewDialog') previewDialog?: ElementRef<HTMLDialogElement>;

  private readonly backend = inject(Backend);
  private readonly platform = inject(NativePlatform);
  private readonly cd = inject(ChangeDetectorRef);

  readonly formatBytes = formatBytes;
  readonly actionLabels = actionLabels;
  readonly rowLabels = rowLabels;

  kit: MinuiKitStatus | null = null;
  cards: MinuiCardOption[] = [];
  cardId = '';
  deviceId = '';
  logoId = '';
  keepTools = new Set<string>();
  busy = '';
  error = '';
  notice = '';
  summary: MinuiImportSummary | null = null;
  preview: MinuiPreview | null = null;
  progress: MinuiApplyProgress | null = null;
  report: MinuiApplyReport | null = null;
  showKept = false;

  async ngOnInit() {
    await this.run('Reading the MinUI kit…', async () => {
      this.applyKit(await this.backend.call('minui_kit_status'));
      await this.loadCards();
    });
  }

  get devices() { return this.kit?.config.devices ?? []; }
  get device() { return this.devices.find(device => device.id === this.deviceId) ?? null; }
  get card() { return this.cards.find(card => card.cardId === this.cardId) ?? null; }
  get cardReady() { return !!this.card && !this.card.reason && !!this.device; }
  get logo() { return this.kit?.logos.find(logo => logo.id === this.logoId) ?? null; }
  get toolChoices() {
    const tools = new Set([...(this.kit?.config.keepTools ?? []), ...this.keepTools]);
    for (const name of ['ADBD', 'Bootlogo', 'Clock', 'Files', 'IP', 'Input', 'Remove Loading', 'Reset Stick', 'Toggle 560p']) tools.add(name);
    tools.delete('Bootlogo');
    return [...tools].sort((a, b) => a.localeCompare(b));
  }
  get visibleRows() {
    return (this.preview?.rows ?? []).filter(row => this.showKept || row.kind !== 'keep');
  }

  logoIssue(logo: MinuiBootLogo) {
    return logo.devices.find(entry => entry.device === this.deviceId)?.issue ?? null;
  }

  deviceLabel(id: string) {
    return this.devices.find(device => device.id === id)?.label ?? id;
  }

  async refresh() {
    await this.run('Reading cards…', async () => {
      this.applyKit(await this.backend.call('minui_kit_status'));
      await this.loadCards();
    });
  }

  selectCard(cardId: string) {
    this.cardId = cardId;
    const guess = guessMinuiDevice(this.devices, this.card?.device ?? null);
    if (guess) this.deviceId = guess;
  }

  toggleTool(name: string, keep: boolean) {
    if (keep) this.keepTools.add(name);
    else this.keepTools.delete(name);
  }

  async importKit() {
    const folder = await this.platform.chooseFolder({ title: MINUI_FOLDER_PICKER });
    if (!folder) return;
    await this.run('Importing MinUI into the kit…', async () => {
      this.applyKit(await this.backend.call('import_minui_kit', { folder }));
    });
  }

  async importFromCard() {
    if (!this.cardId) return;
    await this.run('Importing customizations from the card…', async () => {
      this.applyKit(await this.backend.call('import_minui_from_card', { cardId: this.cardId }));
    });
  }

  async addLogos() {
    const paths = await this.platform.chooseFiles({
      title: MINUI_LOGO_PICKER, filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'webp'] }],
    });
    if (!paths?.length) return;
    await this.run('Adding boot logos…', async () => {
      const before = new Set(this.kit?.logos.map(logo => logo.id));
      this.applyKit(await this.backend.call('add_minui_boot_logos', { paths }));
      this.logoId ||= this.kit?.logos.find(logo => !before.has(logo.id))?.id ?? '';
    });
  }

  async rotateLogo(id: string) {
    await this.run('Rotating the boot logo…', async () => {
      this.applyKit(await this.backend.call('rotate_minui_boot_logo', { id }));
    });
  }

  async removeLogo(id: string) {
    await this.run('Removing the boot logo…', async () => {
      this.applyKit(await this.backend.call('remove_minui_boot_logo', { id }));
      if (this.logoId === id) this.logoId = '';
    });
  }

  async review(action: MinuiAction) {
    if (!this.cardReady) return;
    await this.run('Reading the card…', async () => {
      this.report = null;
      this.progress = null;
      this.showKept = false;
      this.preview = await this.backend.call('preview_minui_plan', {
        cardId: this.cardId,
        request: {
          action, device: this.deviceId, logoId: action === 'bootLogo' ? this.logoId || null : null,
          keepTools: action === 'install' || action === 'tools' ? [...this.keepTools] : null,
        },
      });
      this.cd.detectChanges();
      this.previewDialog?.nativeElement.showModal();
    });
  }

  async apply() {
    const preview = this.preview;
    if (!preview) return;
    await this.run(`${actionLabels[preview.action].title}…`, async () => {
      this.report = await this.backend.call('apply_minui_plan', {
        planId: preview.planId,
        progress: update => { this.progress = update; this.cd.markForCheck(); },
      });
      this.notice = this.reportLine(this.report);
    }, true);
  }

  closePreview() {
    this.previewDialog?.nativeElement.close();
  }

  onPreviewClose() {
    this.preview = null;
    this.progress = null;
    this.report = null;
  }

  reportLine(report: MinuiApplyReport) {
    const parts = [
      report.files && `${report.files} ${report.files === 1 ? 'file' : 'files'} added`,
      report.folders && `${report.folders} ${report.folders === 1 ? 'folder' : 'folders'} created`,
      report.replaced && `${report.replaced} replaced`,
      report.renamed && `${report.renamed} renamed`,
    ].filter(Boolean);
    return parts.length ? `Done: ${parts.join(', ')}.` : 'Done: the card already matched.';
  }

  private applyKit(update: MinuiKitUpdate) {
    const first = !this.kit;
    this.kit = update.status;
    this.summary = update.summary;
    if (first) this.keepTools = new Set(update.status.config.keepTools);
    if (!this.deviceId) this.deviceId = update.status.config.devices[0]?.id ?? '';
    if (this.logoId && !update.status.logos.some(logo => logo.id === this.logoId)) this.logoId = '';
  }

  private async loadCards() {
    this.cards = minuiCardOptions((await this.backend.call('list_cards')).cards);
    if (!this.cards.some(card => card.cardId === this.cardId)) {
      const first = this.cards.find(card => !card.reason);
      if (first) this.selectCard(first.cardId);
      else this.cardId = '';
    }
  }

  private async run(label: string, job: () => Promise<void>, keepDialog = false) {
    if (this.busy) return;
    this.busy = label;
    this.error = '';
    if (!keepDialog) this.notice = '';
    this.activity.emit(label);
    try {
      await job();
    } catch (error) {
      this.error = errorMessage(error);
    } finally {
      this.busy = '';
      this.activity.emit('');
      this.cd.markForCheck();
    }
  }
}
