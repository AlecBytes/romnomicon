import { ChangeDetectorRef, Component, OnInit, inject } from '@angular/core';
import { Backend } from './backend/backend';
import { errorMessage } from './ui-shared';

export type ScrapeMedia = 'boxArt' | 'screenshot' | 'titleScreen' | 'box3d' | 'cartridge' | 'logo';
export type ScrapeProvider = 'automatic' | 'libretro' | 'screenscraper';
export interface ScraperPreferences {
  provider: ScrapeProvider;
  media: ScrapeMedia;
  fallback: boolean;
  region: string;
  regionFallback: boolean;
}

export const scraperDefaults: ScraperPreferences = {
  provider: 'automatic', media: 'boxArt', fallback: true, region: 'rom', regionFallback: true,
};
export const mediaOptions: readonly { id: ScrapeMedia; label: string }[] = [
  { id: 'boxArt', label: '2D box art' }, { id: 'screenshot', label: 'Screenshot' },
  { id: 'titleScreen', label: 'Title screen' }, { id: 'box3d', label: '3D box art' },
  { id: 'cartridge', label: 'Cartridge art' }, { id: 'logo', label: 'Logo' },
];
export const providerOptions: readonly { id: ScrapeProvider; label: string }[] = [
  { id: 'automatic', label: 'Automatic' }, { id: 'libretro', label: 'Libretro' },
  { id: 'screenscraper', label: 'ScreenScraper' },
];
export const regionOptions = [
  { id: 'rom', label: 'Match ROM region' }, { id: 'us', label: 'United States' },
  { id: 'eu', label: 'Europe' }, { id: 'jp', label: 'Japan' }, { id: 'wor', label: 'World' },
  { id: 'au', label: 'Australia' }, { id: 'br', label: 'Brazil' }, { id: 'cn', label: 'China' }, { id: 'kr', label: 'South Korea' },
];

export interface ScrapeItem { system: string; path: string; pcHint?: string; }
export type ScrapeTarget =
  | { scope: 'items'; items: ScrapeItem[] }
  | { scope: 'system'; system: string }
  | { scope: 'library' }
  | { scope: 'manual'; choiceId: string };
export interface ScrapeOptions { media: ScrapeMedia; replace: boolean; }
export interface ScrapeProgress {
  jobId: string;
  queued: number;
  processed: number;
  downloaded: number;
  skipped: number;
  unmatched: number;
  failed: number;
  current?: string;
}
export interface ScrapeCandidate { id: string; title: string; provider: string; region?: string; }
export interface ScrapeResult {
  item: ScrapeItem;
  status: 'downloaded' | 'skipped' | 'unmatched' | 'failed' | 'review' | 'unsupported';
  message: string;
  provider?: string;
  region?: string;
  candidates?: ScrapeCandidate[];
}
export type ScreenScraperIssue = 'apiSetupMissing' | 'apiCredentialsRejected' | 'personalAccount' | 'signInFailed';
export interface ScrapeReport extends ScrapeProgress {
  cancelled: boolean;
  results: ScrapeResult[];
  screenScraperIssue?: ScreenScraperIssue;
}
export const scrapeStatusLabels: Record<ScrapeResult['status'], string> = {
  downloaded: 'Downloaded', skipped: 'Skipped', unmatched: 'Unmatched',
  failed: 'Failed', review: 'Review match', unsupported: 'Unsupported',
};

export interface ScraperAccount { configured: boolean; username?: string; }

@Component({
  selector: 'scraper-account',
  templateUrl: './scraper-account.html',
})
export class ScraperAccountSettings implements OnInit {
  private readonly change = inject(ChangeDetectorRef);
  private readonly backend = inject(Backend);
  account: ScraperAccount | null = null;
  busy = false;
  message = '';
  error = '';

  ngOnInit() {
    void this.run(() => this.backend.call('scraper_account_status'));
  }

  async save(event: Event, username: HTMLInputElement, password: HTMLInputElement) {
    event.preventDefault();
    if (this.busy) return;
    const credentials = {
      username: username.value.trim() || undefined,
      password: password.value || undefined,
    };
    password.value = '';
    if (await this.run(() => this.backend.call('save_scraper_account', { credentials }), 'ScreenScraper account saved.')) {
      username.value = '';
    }
  }

  test() {
    return this.run(() => this.backend.call('test_scraper_account'), 'ScreenScraper connection verified.');
  }

  disconnect() {
    return this.run(() => this.backend.call('disconnect_scraper_account'), 'ScreenScraper account disconnected.');
  }

  private async run(request: () => Promise<ScraperAccount>, message = '') {
    if (this.busy) return;
    this.busy = true;
    this.message = '';
    this.error = '';
    try {
      this.account = await request();
      this.message = message;
      return true;
    } catch (error) {
      this.error = errorMessage(error);
      return false;
    } finally {
      this.busy = false;
      this.change.markForCheck();
    }
  }
}
