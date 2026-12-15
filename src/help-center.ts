import { afterNextRender, Component, inject, Injector, input, output, signal, computed } from '@angular/core';
import { articles, Guide, needsLibrary, searchHelp, titles, Topic, WorkspacePage } from './help-content';

@Component({
  selector: 'help-center',
  templateUrl: './help-center.html',
  styleUrl: './help-center.css',
})
export class HelpCenter {
  readonly initial = input.required<Topic>();
  readonly hasLibrary = input.required<boolean>();
  readonly navigate = output<WorkspacePage>();
  readonly titles = titles;
  readonly needsLibrary = needsLibrary;
  readonly query = signal('');
  readonly results = computed(() => searchHelp(this.query()));
  private readonly injector = inject(Injector);
  topic: Topic = 'start';
  expanded = new Set<number>([0]);

  get article() { return articles[this.topic]; }
  get shortcut() {
    return this.topic === 'start' || this.topic === 'troubleshooting' ? null : this.topic;
  }

  ngOnInit() { this.topic = this.initial(); }

  reset() {
    this.query.set('');
    this.select('start');
  }

  select(id: Topic, guide?: Guide) {
    this.topic = id;
    const index = guide ? this.article.guides.indexOf(guide) : 0;
    this.expanded = new Set([index]);
    afterNextRender(() => {
      const target = document.getElementById(guide ? 'guide-' + index : 'article-title');
      target?.focus({ preventScroll: true });
      target?.scrollIntoView({ block: 'start' });
    }, { injector: this.injector });
  }

  toggle(index: number) {
    if (this.expanded.has(index)) this.expanded.delete(index);
    else this.expanded.add(index);
  }
}
