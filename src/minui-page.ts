import { ChangeDetectorRef, Component, ElementRef, EventEmitter, inject, OnDestroy, OnInit, Output, ViewChild } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { Backend, NativePlatform } from './backend/backend';
import type {
  MinuiAction, MinuiApplyProgress, MinuiApplyReport, MinuiBootLogo, MinuiDevice, MinuiImageSlot, MinuiImageSlotId, MinuiImportSummary,
  MinuiKitStatus, MinuiKitUpdate, MinuiMap, MinuiPak, MinuiPreview, MinuiRowKind, MinuiSavedImage,
} from './backend/minui';
import type { CardView, CompareHandoff } from './cards-shared';
import { errorMessage, formatBytes } from './ui-shared';

export const MINUI_FOLDER_PICKER = 'Choose your MinUI folder';
export const MINUI_RELEASE_PICKER = 'Choose the folder with the new MinUI release';
export const MINUI_LOGO_PICKER = 'Choose boot logo images';
export const MINUI_IMAGE_PICKER = 'Choose an image';
export const MINUI_MAP_PICKER = 'Choose a map.txt file';
export const MINUI_MAP_SAVE_PICKER = 'Choose a folder to save the map.txt in';
export const MINUI_PAK_PICKER = 'Choose the new tool folder';
export const MINUI_ADD_PAK_PICKER = 'Choose the .pak folder of the tool to add';
const IMAGE_FILTERS = [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'webp'] }];
const MAP_FILTERS = [{ name: 'map.txt', extensions: ['txt'] }];
const imageSourceLabels: Record<MinuiImageSlot['source'], string> = {
  custom: 'Your image', local: 'Your default', folder: 'From your MinUI folder', default: 'Built in', none: 'None',
};
const mapSourceLabels: Record<MinuiMap['source'], string> = { custom: 'Your file', default: 'Built in', none: 'None' };

/** The card steps, in the order the page lists them. */
export const SETUP_ACTIONS: MinuiAction[] = ['install', 'tools', 'bootLogo', 'customizations', 'shortcuts'];

/** A step on the page's rail: done (green), needed (amber) or optional. */
export interface MinuiStep { id: string; title: string; state: 'done' | 'needed' | 'optional'; status: string; }

const actionLabels: Record<MinuiAction, { title: string; apply: string }> = {
  install: { title: 'Install or repair MinUI', apply: 'Install' },
  bootLogo: { title: 'Set boot logo', apply: 'Set boot logo' },
  customizations: { title: 'Update your customizations', apply: 'Update the card' },
  tools: { title: 'Choose enabled tools', apply: 'Apply tool changes' },
  shortcuts: { title: 'Set fast-forward shortcuts', apply: 'Set shortcuts' },
};
const rowLabels: Record<MinuiRowKind, string> = { add: 'Add', keep: 'Keep', replace: 'Replace', rename: 'Rename', note: 'Note' };

/** A registered card the page can work on; unusable cards stay listed with the reason. */
export interface MinuiCardOption {
  cardId: string; name: string; device: string | null; reason: string | null;
  /** The mounted volume, when connected. */
  root: string | null; identity: string | null;
  /** The card's default list for Compare. */
  listId: string | null;
}

export function minuiCardOptions(cards: CardView[]): MinuiCardOption[] {
  return cards
    .filter(card => card.registered && card.cardId)
    .map(card => ({
      cardId: card.cardId!,
      name: card.record?.name || card.drive?.label || 'Unnamed card',
      device: card.record?.device ? `${card.record.device.name} ${card.record.device.variant}`.trim() : null,
      reason: card.status === 'connected' ? null : card.status === 'disconnected' ? 'not connected' : 'needs attention on SD Cards',
      root: card.drive?.root ?? null,
      identity: card.drive?.identity ?? null,
      listId: card.defaultList?.state === 'ok' ? card.defaultList.id : null,
    }))
    .sort((a, b) => Number(!!a.reason) - Number(!!b.reason) || a.name.localeCompare(b.name));
}

/** A blob URL for an image `data:` URL (base64 or percent-encoded), or null if it is not one. */
export function blobUrl(dataUrl: string): string | null {
  const match = /^data:(image\/[\w.+-]+)(;base64)?,(.*)$/s.exec(dataUrl);
  if (!match) return null;
  try {
    const bytes = match[2]
      ? Uint8Array.from(atob(match[3]), char => char.charCodeAt(0))
      : new TextEncoder().encode(decodeURIComponent(match[3]));
    return URL.createObjectURL(new Blob([bytes], { type: match[1] }));
  } catch {
    return null;
  }
}

/** The supported device a card's registered device name most likely is. */
export function guessMinuiDevice(devices: MinuiDevice[], name: string | null): string | null {
  const text = (name ?? '').toLowerCase();
  if (!text.includes('miyoo')) return null;
  if (text.includes('flip')) return devices.find(device => /flip/i.test(device.label))?.id ?? null;
  if (text.includes('plus') || text.includes('mini')) return devices.find(device => /plus/i.test(device.label))?.id ?? null;
  return null;
}

/**
 * The MinUI page: imports the owner's MinUI releases into the app's kit, lets
 * the owner replace the built-in images, map.txt files and tools with their
 * own, and sets up a registered card from it. A rail beside the sections shows
 * which steps are done. Every card change is previewed first and written only
 * after the owner applies that preview; the backend owns the plan and refuses
 * it if the card changed.
 */
@Component({ selector: 'minui-page', templateUrl: './minui-page.html', imports: [NgTemplateOutlet] })
export class MinuiPage implements OnInit, OnDestroy {
  @Output() activity = new EventEmitter<string>();
  /** Opens Compare with the card after its first boot. */
  @Output() compare = new EventEmitter<CompareHandoff>();
  /** A card was ejected from this page. */
  @Output() ejected = new EventEmitter<string>();
  @ViewChild('previewDialog') previewDialog?: ElementRef<HTMLDialogElement>;
  @ViewChild('errorDialog') errorDialog?: ElementRef<HTMLDialogElement>;
  @ViewChild('savedPickerDialog') savedPickerDialog?: ElementRef<HTMLDialogElement>;
  @ViewChild('firstBootDialog') firstBootDialog?: ElementRef<HTMLDialogElement>;
  @ViewChild('mapFormatDialog') mapFormatDialog?: ElementRef<HTMLDialogElement>;
  @ViewChild('savedDialog') savedDialog?: ElementRef<HTMLDialogElement>;

  private readonly backend = inject(Backend);
  private readonly platform = inject(NativePlatform);
  private readonly cd = inject(ChangeDetectorRef);

  readonly formatBytes = formatBytes;
  readonly actionLabels = actionLabels;
  readonly rowLabels = rowLabels;
  readonly mapSourceLabels = mapSourceLabels;
  readonly setupActions = SETUP_ACTIONS;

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
  /** A failed page action, shown in a popup so it is seen wherever the page is scrolled. */
  failure: { action: string; message: string } | null = null;
  /** The menu image the saved-images picker chooses for. */
  savedFor: MinuiImageSlot | null = null;
  /** After an install: the card to boot once in the device, then compare. */
  firstBoot: { cardId: string; name: string; device: string; ejected: boolean; confirmReader: boolean; error: string } | null = null;
  private installApplied = false;
  /** The map.txt copy saved last, shown in the saved dialog. */
  savedPath: string | null = null;
  savedError = '';
  /** The card step being reviewed or applied, for the section's own progress. */
  activeAction: MinuiAction | null = null;
  /** Per card and device: what each card step did in this session. */
  private readonly outcomes = new Map<string, Partial<Record<MinuiAction, string>>>();
  /** Tool names already seen, so a newly added tool starts ticked. */
  private readonly knownPaks = new Set<string>();

  /** Logo thumbnails as blob URLs, keyed by their data URL; the app's content policy does not allow `data:` images. */
  private readonly thumbnails = new Map<string, string>();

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
  /**
   * The Extra tools step is hidden for now (2026-12-09): MinPoke, its only
   * bundled tool, is becoming an mGBA ROM. The kit commands stay, so showing the
   * step again only needs this flag.
   */
  readonly showExtraTools = false;
  /** Tools the release does not include, for the chosen device. */
  get paks() { return (this.kit?.paks ?? []).filter(pak => pak.platform === this.device?.platform); }
  /** The owner's own images, map.txt files and tools for the chosen device. */
  get customizations() {
    const kit = this.kit;
    if (!kit) return 0;
    return [...kit.menu, ...kit.systems].filter(image => image.source === 'custom').length
      + kit.maps.filter(map => map.source === 'custom').length
      + this.paks.filter(pak => pak.source === 'custom').length;
  }
  get steps(): MinuiStep[] {
    const kit = this.kit;
    const release = kit?.release;
    const card = this.card;
    const images = kit ? [...kit.menu, ...kit.systems] : [];
    const own = (count: number, noun: string) => count ? `${count} of your own ${noun}` : 'Built-in defaults';
    const ready = !!release && this.cardReady;
    return [
      { id: 'kit', title: 'MinUI release', state: release ? 'done' : 'needed', status: release ? release.version : 'Import a MinUI release' },
      {
        id: 'card', title: 'Card', state: this.cardReady ? 'done' : 'needed',
        status: this.cardReady ? `${card!.name} · ${this.device!.label}` : card?.reason ? `${card.name} is ${card.reason}` : 'Choose a connected card',
      },
      { id: 'logos', title: 'Boot logo', state: this.logo ? 'done' : 'optional', status: this.logo ? this.logo.name : 'Optional' },
      { id: 'images', title: 'Images', state: 'done', status: own(images.filter(image => image.source === 'custom').length, 'images') },
      { id: 'maps', title: 'Map files', state: 'done', status: own(kit?.maps.filter(map => map.source === 'custom').length ?? 0, 'map.txt files') },
      ...(this.showExtraTools ? [{ id: 'tools', title: 'Extra tools', state: 'done' as const, status: own(this.paks.filter(pak => pak.source === 'custom').length, 'tools') }] : []),
      {
        id: 'setup', title: 'Set up the card', state: ready ? 'done' : 'needed',
        status: !ready ? `Waiting for ${[!release && 'a release', !this.cardReady && 'a card'].filter(Boolean).join(' and ')}`
          : this.setupDone ? `${this.setupDone} of ${SETUP_ACTIONS.length} steps done on this card` : 'Ready to review',
      },
    ];
  }
  step(id: string) { return this.steps.find(step => step.id === id)!; }
  get savedCount() { return this.kit?.savedImages.length ?? 0; }
  get logo() { return this.kit?.logos.find(logo => logo.id === this.logoId) ?? null; }
  /** What each card step did on the selected card and device in this session. */
  get setupOutcomes(): Partial<Record<MinuiAction, string>> {
    return this.outcomes.get(`${this.cardId}|${this.deviceId}`) ?? {};
  }
  get setupDone() {
    const outcomes = this.setupOutcomes;
    return SETUP_ACTIONS.filter(action => outcomes[action]).length;
  }
  get toolChoices() {
    const tools = new Set([...(this.kit?.config.keepTools ?? []), ...this.keepTools, ...this.paks.map(pak => pak.name)]);
    for (const name of ['ADBD', 'Bootlogo', 'Clock', 'Files', 'IP', 'Input', 'Remove Loading', 'Reset Stick', 'Toggle 560p']) tools.add(name);
    tools.delete('Bootlogo');
    return [...tools].sort((a, b) => a.localeCompare(b));
  }
  get visibleRows() {
    return (this.preview?.rows ?? []).filter(row => this.showKept || row.kind !== 'keep');
  }

  ngOnDestroy() {
    for (const url of this.thumbnails.values()) URL.revokeObjectURL(url);
    this.thumbnails.clear();
  }

  thumbnail(image: MinuiBootLogo | MinuiImageSlot) {
    return image.thumbnail ? this.thumbnails.get(image.thumbnail) ?? null : null;
  }

  imageSourceLabel(image: MinuiImageSlot) {
    return imageSourceLabels[image.source];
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

  /** Imports a MinUI folder; its release becomes the default. */
  async importKit() {
    const folder = await this.platform.chooseFolder({ title: this.kit?.releases.length ? MINUI_RELEASE_PICKER : MINUI_FOLDER_PICKER });
    if (!folder) return;
    await this.run('Importing MinUI into the kit…', async () => {
      this.applyKit(await this.backend.call('import_minui_kit', { folder }));
    });
  }

  async setDefaultRelease(version: string) {
    if (!version || version === this.kit?.release?.version) return;
    await this.run('Choosing the release…', async () => {
      this.applyKit(await this.backend.call('set_default_minui_release', { version }));
      this.notice = `${version} is now the release card setup uses.`;
    });
  }

  async addLogos() {
    const paths = await this.platform.chooseFiles({
      title: MINUI_LOGO_PICKER, filters: IMAGE_FILTERS,
    });
    if (!paths?.length) return;
    await this.run('Adding boot logos…', async () => {
      this.applyKit(await this.backend.call('add_minui_boot_logos', { paths }));
    });
  }

  async selectLogo(id: string) {
    const previous = this.logoId;
    this.logoId = id;
    await this.run('Saving the boot logo choice…', async () => {
      try {
        this.applyKit(await this.backend.call('select_minui_boot_logo', { id }));
      } catch (error) {
        // Show the logo that is still saved, not the one that failed.
        this.logoId = previous;
        throw error;
      }
    });
  }

  async flipLogo(id: string) {
    await this.run('Flipping the boot logo…', async () => {
      this.applyKit(await this.backend.call('flip_minui_boot_logo', { id }));
    });
  }

  async chooseImage(image: MinuiImageSlot) {
    const paths = await this.platform.chooseFiles({ title: MINUI_IMAGE_PICKER, filters: IMAGE_FILTERS, multiple: false });
    if (!paths?.length) return;
    await this.run(`Setting the ${image.name} image…`, async () => {
      this.applyKit(await this.backend.call('set_minui_image', { slot: image.slot, path: paths[0] }));
    });
  }

  async flipImage(slot: MinuiImageSlotId) {
    await this.run('Flipping the image…', async () => {
      this.applyKit(await this.backend.call('flip_minui_image', { slot }));
    });
  }

  async resetImage(slot: MinuiImageSlotId) {
    await this.run('Going back to the default image…', async () => {
      this.applyKit(await this.backend.call('reset_minui_image', { slot }));
    });
  }

  async uploadMap(map: MinuiMap) {
    const paths = await this.platform.chooseFiles({ title: MINUI_MAP_PICKER, filters: MAP_FILTERS, multiple: false });
    if (!paths?.length) return;
    await this.run(`Setting the ${map.name} map.txt…`, async () => {
      this.applyKit(await this.backend.call('set_minui_map', { key: map.key, path: paths[0] }));
    });
  }

  async exportMap(map: MinuiMap) {
    const folder = await this.platform.chooseFolder({ title: MINUI_MAP_SAVE_PICKER });
    if (!folder) return;
    await this.run(`Saving the ${map.name} map.txt…`, async () => {
      this.savedPath = await this.backend.call('export_minui_map', { key: map.key, folder });
      this.savedError = '';
      this.cd.detectChanges();
      this.savedDialog?.nativeElement.showModal();
    });
  }

  async openSavedFolder() {
    this.savedError = '';
    try {
      await this.backend.call('open_minui_export_folder');
    } catch (error) {
      this.savedError = errorMessage(error);
    }
    this.cd.markForCheck();
  }

  closeSaved() {
    this.savedDialog?.nativeElement.close();
  }

  showMapFormat() {
    this.mapFormatDialog?.nativeElement.showModal();
  }

  closeMapFormat() {
    this.mapFormatDialog?.nativeElement.close();
  }

  closeFailure() {
    this.errorDialog?.nativeElement.close();
  }

  savedThumbnail(image: MinuiSavedImage) {
    return image.thumbnail ? this.thumbnails.get(image.thumbnail) ?? null : null;
  }

  openSavedPicker(image: MinuiImageSlot) {
    this.savedFor = image;
    this.cd.detectChanges();
    this.savedPickerDialog?.nativeElement.showModal();
  }

  closeSavedPicker() {
    this.savedPickerDialog?.nativeElement.close();
  }

  async useSavedImage(saved: MinuiSavedImage) {
    const slot = this.savedFor;
    if (!slot) return;
    await this.run(`Using ${saved.name} for ${slot.name}…`, async () => {
      this.applyKit(await this.backend.call('use_saved_minui_image', { slot: slot.slot, id: saved.id }));
      this.closeSavedPicker();
    });
  }

  async removeSavedImage(saved: MinuiSavedImage) {
    await this.run(`Removing the saved ${saved.name}…`, async () => {
      this.applyKit(await this.backend.call('remove_saved_minui_image', { id: saved.id }));
    });
  }

  /** Ejects the card in the first-boot popup; a reader with several slots asks first. */
  async ejectForFirstBoot(allowReader = false) {
    const boot = this.firstBoot;
    const option = this.cards.find(card => card.cardId === boot?.cardId);
    if (!boot || !option?.root || !option.identity) {
      if (boot) boot.error = 'The card is not connected. If you already removed it, go on with the next step.';
      return;
    }
    boot.error = '';
    try {
      const result = await this.backend.call('eject_sd_card', { root: option.root, identity: option.identity, allowReader });
      if (result === 'confirmReader') {
        if (allowReader) throw new Error('The card reader changed. Refresh and try again.');
        boot.confirmReader = true;
        return;
      }
      boot.confirmReader = false;
      boot.ejected = true;
      this.ejected.emit(option.root);
    } catch (error) {
      boot.error = errorMessage(error);
    } finally {
      this.cd.markForCheck();
    }
  }

  /** Once the card is back in this PC after its first boot, opens Compare with it. */
  async continueAfterFirstBoot() {
    const boot = this.firstBoot;
    if (!boot) return;
    boot.error = '';
    try {
      this.cards = minuiCardOptions((await this.backend.call('list_cards')).cards);
      const option = this.cards.find(card => card.cardId === boot.cardId);
      if (!option?.root || !option.identity || option.reason) {
        boot.error = `Put ${boot.name} back into this PC first; it is ${option?.reason ?? 'not connected'}. Windows can take a few seconds to show it.`;
        return;
      }
      this.firstBootDialog?.nativeElement.close();
      this.compare.emit({ root: option.root, identity: option.identity, listId: option.listId });
    } catch (error) {
      boot.error = errorMessage(error);
    } finally {
      this.cd.markForCheck();
    }
  }

  closeFirstBoot() {
    this.firstBootDialog?.nativeElement.close();
  }

  async resetMap(map: MinuiMap) {
    await this.run(`Going back to the built-in ${map.name} map.txt…`, async () => {
      this.applyKit(await this.backend.call('reset_minui_map', { key: map.key }));
    });
  }

  async loadPak(pak: MinuiPak) {
    const folder = await this.platform.chooseFolder({ title: MINUI_PAK_PICKER });
    if (!folder) return;
    await this.run(`Loading the new ${pak.name}…`, async () => {
      this.applyKit(await this.backend.call('set_minui_pak', { platform: pak.platform, name: pak.name, folder }));
      this.notice = `${pak.name} from ${folder} will be used on cards.`;
    });
  }

  async addPak() {
    const platform = this.device?.platform;
    if (!platform) return;
    const folder = await this.platform.chooseFolder({ title: MINUI_ADD_PAK_PICKER });
    if (!folder) return;
    await this.run('Adding the tool…', async () => {
      const update = await this.backend.call('add_minui_pak', { platform, folder });
      const name = update.summary?.imported[0];
      this.applyKit({ ...update, summary: null });
      if (name) this.notice = `${name} was added. Install MinUI puts it on cards, enabled unless you untick it under Tools.`;
    });
  }

  async resetPak(pak: MinuiPak) {
    await this.run(pak.bundled ? `Going back to the built-in ${pak.name}…` : `Removing ${pak.name}…`, async () => {
      this.applyKit(await this.backend.call('reset_minui_pak', { platform: pak.platform, name: pak.name }));
    });
  }

  async removeLogo(id: string) {
    await this.run('Removing the boot logo…', async () => {
      this.applyKit(await this.backend.call('remove_minui_boot_logo', { id }));
    });
  }

  async review(action: MinuiAction) {
    if (!this.cardReady) return;
    this.activeAction = action;
    await this.run(`Reviewing: ${actionLabels[action].title}…`, async () => {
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
      if (!this.preview.adds && !this.preview.replaces && !this.preview.renames) this.record(action, 'Already up to date.');
      this.cd.detectChanges();
      this.previewDialog?.nativeElement.showModal();
    });
    if (!this.preview) this.activeAction = null;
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
      this.record(preview.action, this.notice);
      if (preview.action === 'install') this.installApplied = true;
    }, true);
  }

  private record(action: MinuiAction, line: string) {
    const key = `${this.cardId}|${this.deviceId}`;
    this.outcomes.set(key, { ...this.outcomes.get(key), [action]: line });
  }

  closePreview() {
    this.previewDialog?.nativeElement.close();
  }

  onPreviewClose() {
    this.activeAction = null;
    this.preview = null;
    this.progress = null;
    this.report = null;
    this.error = '';
    if (this.installApplied && this.card) {
      // MinUI unpacks itself on the device's first boot; walk the owner through it, then compare.
      this.installApplied = false;
      this.firstBoot = { cardId: this.card.cardId, name: this.card.name, device: this.device?.label ?? 'handheld', ejected: false, confirmReader: false, error: '' };
      this.cd.detectChanges();
      this.firstBootDialog?.nativeElement.showModal();
    }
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
    for (const pak of update.status.paks) {
      // A tool the owner just added starts enabled; later choices are kept.
      if (!first && !this.knownPaks.has(pak.name)) this.keepTools.add(pak.name);
      this.knownPaks.add(pak.name);
    }
    if (!this.deviceId) this.deviceId = update.status.config.devices[0]?.id ?? '';
    this.logoId = update.status.selectedLogoId ?? '';
    const images = [...update.status.logos, ...update.status.menu, ...update.status.systems, ...update.status.savedImages];
    const wanted = new Set(images.flatMap(image => image.thumbnail ? [image.thumbnail] : []));
    for (const [data, url] of this.thumbnails) {
      if (!wanted.has(data)) {
        URL.revokeObjectURL(url);
        this.thumbnails.delete(data);
      }
    }
    for (const data of wanted) {
      if (this.thumbnails.has(data)) continue;
      const url = blobUrl(data);
      if (url) this.thumbnails.set(data, url);
    }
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
      if (keepDialog || this.preview) {
        // The review dialog shows its own error.
        this.error = errorMessage(error);
      } else {
        this.failure = { action: label.replace(/…$/, ''), message: errorMessage(error) };
        this.cd.detectChanges();
        this.errorDialog?.nativeElement.showModal();
      }
    } finally {
      this.busy = '';
      this.activity.emit('');
      this.cd.markForCheck();
    }
  }
}
