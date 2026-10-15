import { en, type TKey } from "./en";

export type { TKey };

type Dict = Record<TKey, string>;

const locales: Record<string, Dict> = { en };
let current: Dict = en;

export function setLocale(code: string): void {
  current = locales[code] ?? en;
}

/** Translate a key, replacing `{name}` placeholders with params. */
export function t(key: TKey, params?: Record<string, string | number>): string {
  const template = current[key] ?? en[key] ?? key;
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (m, name: string) =>
    name in params ? String(params[name]) : m,
  );
}

/** Translate a dynamic key (e.g. built from an enum value) with a fallback. */
export function tDyn(key: string, fallback?: string): string {
  return (current as Record<string, string>)[key] ?? fallback ?? key;
}
