import { create } from "zustand";
import { en, type TKey } from "./en";
import { de } from "./de";
import type { Language } from "../types/generated/Language";

export type { TKey };

type Dict = Record<TKey, string>;

const locales: Record<Language, Dict> = { en, de };
let current: Dict = en;

export const useLocale = create<{ code: Language }>(() => ({ code: "en" }));

export function setLocale(code: string): void {
  const locale = code === "de" ? "de" : "en";
  current = locales[locale];
  document.documentElement.lang = locale;
  useLocale.setState({ code: locale });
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
