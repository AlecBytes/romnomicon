import { TestBed } from '@angular/core/testing';
import { HelpCenter } from './help-center';
import { articles, groups, pages, searchHelp, titles } from './help-content';

describe('Help Center', () => {
  it('lists each complete topic exactly once', () => {
    const topics = groups.flatMap(group => group.topics);
    expect([...topics].sort()).toEqual(Object.keys(articles).sort());
    expect(pages).toHaveLength(10);
    for (const id of topics) {
      const article = articles[id];
      expect(titles[id]).toBeTruthy();
      expect(article.overview).toBeTruthy();
      expect(article.features.length).toBeGreaterThan(0);
      expect(article.notes.length).toBeGreaterThan(0);
      expect(article.guides.length).toBeGreaterThan(0);
      for (const guide of article.guides) {
        expect(guide.title).toBeTruthy();
        expect(guide.steps.length).toBeGreaterThan(1);
      }
    }
  });

  it('searches titles, features, guide titles, steps and notes without case sensitivity', () => {
    const ids = (q: string) => searchHelp(q).flatMap(group => group.results.map(result => result.id));
    expect(ids('  BACKUP ')).toEqual(expect.arrayContaining(['cards', 'saves', 'settings']));
    expect(ids('getting started')).toContain('start');
    expect(ids('index snapshots')).toContain('library');
    expect(ids('recover the index from files')).toContain('setup');
    expect(ids('confirm fresh index')).toContain('setup');
    expect(ids('same SHA-1')).toContain('saves');
    expect(ids('  ')).toHaveLength(12);
    expect(ids('no-such-guide')).toEqual([]);
  });

  it('provides the manual without any backend and explains unavailable shortcuts', () => {
    const fixture = TestBed.createComponent(HelpCenter);
    fixture.componentRef.setInput('initial', 'library');
    fixture.componentRef.setInput('hasLibrary', false);
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('article button').disabled).toBe(true);
    expect(fixture.nativeElement.textContent).toContain('Open a library in Setup');
    fixture.componentRef.setInput('hasLibrary', true);
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('article button').disabled).toBe(false);
  });
});
