/** Return a copy of `arr` with items `i` and `j` swapped (no-op if out of range). */
export function swapped<T>(arr: readonly T[], i: number, j: number): T[] {
  const out = [...arr];
  const a = out[i];
  const b = out[j];
  if (a === undefined || b === undefined) return out;
  out[i] = b;
  out[j] = a;
  return out;
}
