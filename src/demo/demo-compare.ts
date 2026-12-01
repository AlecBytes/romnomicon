import type { Row, Status } from '../comparison';
import type { ListItem } from '../backend/contracts';
import { nameKey, type DemoEntry } from './demo-state';

/** One ROM as a comparison side sees it. */
export interface SideItem {
  system: string;
  /** Path below the system folder. */
  item: string;
  /** Path shown in results, relative to the side's ROM folder (`<folder>/<item>`). */
  display: string;
  entry: DemoEntry | null;
}

/** All ROMs of one side, grouped by name key. Several paths may share a key. */
export class Inventory {
  readonly byKey = new Map<string, SideItem[]>();
  constructor(readonly items: SideItem[]) {
    for (const item of items) {
      const key = nameKey(item.system, item.item);
      const group = this.byKey.get(key);
      if (group) group.push(item);
      else this.byKey.set(key, [item]);
    }
  }
  paths(key: string) { return (this.byKey.get(key) ?? []).map(item => item.display); }
}

function status(left: string[], right: string[], leftAmbiguous: boolean, rightAmbiguous: boolean): Status {
  if (left.length && right.length) return 'matching';
  if (leftAmbiguous || rightAmbiguous) return 'needs-review';
  if (!left.length && !right.length) return 'missing';
  return left.length ? 'only-a' : 'only-b';
}

function row(item: ListItem, left: Inventory, right: Inventory, leftAmbiguous: boolean, rightAmbiguous: boolean): Row {
  const key = nameKey(item.system, item.path);
  const leftPaths = left.paths(key);
  const rightPaths = right.paths(key);
  return {
    system: item.system, path: item.path, left: leftPaths, right: rightPaths, leftBlocked: [], rightBlocked: [],
    leftAmbiguous, rightAmbiguous, status: status(leftPaths, rightPaths, leftAmbiguous, rightAmbiguous),
  };
}

export interface CompareOutcome { items: ListItem[]; rows: Row[]; entries: (DemoEntry | null)[]; }

/** A saved list against a destination: one row per listed title, in list order (`core::compare_with`). */
export function compareList(items: ListItem[], library: Inventory, destination: Inventory): CompareOutcome {
  const rows = items.map(item => {
    const key = nameKey(item.system, item.path);
    const leftAmbiguous = library.paths(key).length > 1 && !destination.paths(key).length;
    const rightAmbiguous = destination.paths(key).length > 1 && !library.paths(key).length;
    return row(item, library, destination, leftAmbiguous, rightAmbiguous);
  });
  const entries = items.map(item => library.byKey.get(nameKey(item.system, item.path))?.[0]?.entry ?? null);
  return { items, rows, entries };
}

/** Everything on both sides, one row per name key, sorted (`core::compare_inventories`). */
export function compareInventories(source: Inventory, destination: Inventory): CompareOutcome {
  const union = new Map<string, SideItem>();
  for (const item of [...source.items, ...destination.items]) {
    const key = nameKey(item.system, item.item);
    if (!union.has(key)) union.set(key, item);
  }
  const keys = [...union.keys()].sort();
  const items: ListItem[] = [];
  const rows: Row[] = [];
  const entries: (DemoEntry | null)[] = [];
  for (const key of keys) {
    const side = union.get(key)!;
    const item: ListItem = { system: side.system, path: side.item };
    const leftAmbiguous = source.paths(key).length > 1 && !destination.paths(key).length;
    const rightAmbiguous = destination.paths(key).length > 1 && !source.paths(key).length;
    items.push(item);
    rows.push(row(item, source, destination, leftAmbiguous, rightAmbiguous));
    entries.push(source.byKey.get(key)?.[0]?.entry ?? null);
  }
  return { items, rows, entries };
}
