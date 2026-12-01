import { createSignal } from 'solid-js';
import type { LangCode } from '@/types';
import { EN_STRINGS } from './en';
import { VI_STRINGS } from './vi';

const LANG_STORAGE_KEY = 'omnia.studio.lang';

const DICTIONARIES: Record<LangCode, Record<string, string>> = {
  en: EN_STRINGS,
  vi: VI_STRINGS,
};

function detectInitialLang(): LangCode {
  try {
    if (typeof localStorage !== 'undefined') {
      const stored = localStorage.getItem(LANG_STORAGE_KEY);
      if (stored === 'vi' || stored === 'en') return stored;
    }
  } catch {
    // ignore storage errors
  }
  if (typeof document !== 'undefined') {
    const docLang = document.documentElement.lang?.toLowerCase();
    if (docLang === 'en' || docLang.startsWith('en-')) return 'en';
    if (docLang === 'vi' || docLang.startsWith('vi-')) return 'vi';
  }
  return 'vi';
}

const initialLang = detectInitialLang();
if (typeof document !== 'undefined') {
  document.documentElement.lang = initialLang;
}

const [langSignal, setLangSignal] = createSignal<LangCode>(initialLang);

export const langPref = langSignal;

export function setLangPref(lang: LangCode): void {
  const next: LangCode = lang === 'en' ? 'en' : 'vi';
  setLangSignal(next);
  if (typeof document !== 'undefined') {
    document.documentElement.lang = next;
  }
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(LANG_STORAGE_KEY, next);
    }
  } catch {
    // ignore storage quota errors
  }
}

export function locale(): string {
  return langSignal() === 'vi' ? 'vi-VN' : 'en-US';
}

export function t(key: string, params?: Record<string, string | number>): string {
  const lang = langSignal();
  const dict = DICTIONARIES[lang];
  let template: string | undefined;

  if (params && typeof params.count === 'number') {
    const pluralKey = `${key}.${params.count === 1 ? 'one' : 'other'}`;
    template = dict[pluralKey] ?? EN_STRINGS[pluralKey];
  }

  template = template ?? dict[key] ?? EN_STRINGS[key] ?? key;

  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (match, name: string) =>
    Object.prototype.hasOwnProperty.call(params, name) ? String(params[name]) : match,
  );
}

export function fmtNumber(value: unknown, options?: Intl.NumberFormatOptions): string {
  const n = Number(value);
  if (!Number.isFinite(n)) return '—';
  return new Intl.NumberFormat(locale(), options).format(n);
}

export function fmtPercent(fraction: unknown, digits = 1): string {
  const n = Number(fraction);
  if (!Number.isFinite(n)) return '—';
  return new Intl.NumberFormat(locale(), { style: 'percent', maximumFractionDigits: digits }).format(n);
}

export function fmtBytes(bytes: unknown): string {
  const n = Number(bytes);
  if (!Number.isFinite(n) || n < 0) return '—';
  if (n < 1024) return `${fmtNumber(n)} B`;
  if (n < 1024 * 1024) return `${fmtNumber(n / 1024, { maximumFractionDigits: 1 })} KiB`;
  if (n < 1024 * 1024 * 1024) return `${fmtNumber(n / (1024 * 1024), { maximumFractionDigits: 1 })} MiB`;
  return `${fmtNumber(n / (1024 * 1024 * 1024), { maximumFractionDigits: 2 })} GiB`;
}

function toDate(value: unknown): Date | null {
  if (value instanceof Date) return value;
  if (typeof value === 'number' || (typeof value === 'string' && value)) return new Date(value);
  return null;
}

export function fmtTime(value: unknown, withSeconds = false): string {
  const d = toDate(value);
  if (!d || Number.isNaN(d.getTime())) return '—';
  return new Intl.DateTimeFormat(locale(), {
    hour: '2-digit',
    minute: '2-digit',
    second: withSeconds ? '2-digit' : undefined,
    hour12: false,
  }).format(d);
}

export function fmtDateTime(value: unknown): string {
  const d = toDate(value);
  if (!d || Number.isNaN(d.getTime())) return '—';
  return new Intl.DateTimeFormat(locale(), {
    dateStyle: 'medium',
    timeStyle: 'short',
    hour12: false,
  }).format(d);
}

export function fmtRelative(value: unknown, now = Date.now()): string {
  const d = toDate(value);
  if (!d || Number.isNaN(d.getTime())) return '—';
  const seconds = Math.round((d.getTime() - now) / 1000);
  const abs = Math.abs(seconds);
  const rtf = new Intl.RelativeTimeFormat(locale(), { numeric: 'auto' });
  if (abs < 45) return rtf.format(0, 'second');
  if (abs < 3600) return rtf.format(Math.round(seconds / 60), 'minute');
  if (abs < 86400) return rtf.format(Math.round(seconds / 3600), 'hour');
  if (abs < 86400 * 30) return rtf.format(Math.round(seconds / 86400), 'day');
  return fmtDateTime(d);
}
