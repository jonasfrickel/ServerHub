/** Subsequence match with bonuses for prefix, word boundaries and consecutive letters. */
export function score(query: string, text: string): number | null {
  const q = query.trim().toLowerCase();
  if (!q) return 0;
  const t = text.toLowerCase();
  let pos = 0;
  let sum = 0;
  let last = -2;
  for (const char of q) {
    const found = t.indexOf(char, pos);
    if (found < 0) return null;
    sum += 1;
    if (found === 0) sum += 8;
    if (found > 0 && " -_/@".includes(t[found - 1] ?? "")) sum += 4;
    if (found === last + 1) sum += 3;
    sum -= Math.min(found - pos, 10) * 0.1;
    last = found;
    pos = found + 1;
  }
  return sum - t.length * 0.01;
}

export function fuzzyFilter<T>(items: T[], query: string, text: (item: T) => string): T[] {
  return items
    .map((item) => ({ item, rank: score(query, text(item)) }))
    .filter((r): r is { item: T; rank: number } => r.rank !== null)
    .sort((a, b) => b.rank - a.rank)
    .map((r) => r.item);
}
