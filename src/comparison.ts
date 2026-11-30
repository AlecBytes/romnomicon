export type Status = 'matching' | 'only-a' | 'only-b' | 'missing' | 'needs-review';
export type ResultFilter = 'differences' | 'only-a' | 'only-b' | 'needs-review' | 'all';
export type CopyMode = 'to-card' | 'to-library';

export interface Row {
  system: string;
  path: string;
  left: string[];
  right: string[];
  leftBlocked: string[];
  rightBlocked: string[];
  leftAmbiguous: boolean;
  rightAmbiguous: boolean;
  status: Status;
  artwork?: string;
  cardArt?: { status: string; destination: string | null; message?: string };
}

export function summarize(rows: Row[]) {
  const counts: Record<Status, number> = { matching: 0, 'only-a': 0, 'only-b': 0, missing: 0, 'needs-review': 0 };
  for (const row of rows) counts[row.status]++;
  return counts;
}

export function visibleRows(rows: Row[], filter: ResultFilter, query: string, systemLabel: (id: string) => string) {
  const term = query.trim().toLowerCase();
  return rows.map((row, index) => ({ ...row, index, filename: row.path.slice(row.path.lastIndexOf('/') + 1) }))
    .filter(row => {
      const included = filter === 'all' || (filter === 'differences'
        ? row.status !== 'matching' || (!!row.cardArt && row.cardArt.status !== 'present')
        : row.status === filter);
      if (!included || !term) return included;
      return [row.path, row.system, systemLabel(row.system), ...row.left, ...row.right, ...row.leftBlocked, ...row.rightBlocked]
        .some(value => value.toLowerCase().includes(term));
    });
}

export function copySelections(rows: Row[], mode: CopyMode, rowIndex?: number) {
  return rows.flatMap((row, index) => {
    if (rowIndex !== undefined && rowIndex !== index) return [];
    const direction = row.status === 'only-a' ? 'to-card' : row.status === 'only-b' ? 'to-library' : null;
    return direction === mode ? [{ index, direction }] : [];
  });
}
