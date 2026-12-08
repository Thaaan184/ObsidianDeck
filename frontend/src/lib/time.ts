export const DEFAULT_TIMEZONE = 'Asia/Jakarta';

export interface TimezoneOption {
  id: string;
  label: string;
  commonName: string;
  offset: string;
  offsetMinutes: number;
  searchText: string;
}

const FALLBACK_TIMEZONES = [
  'UTC',
  'Pacific/Honolulu',
  'America/Anchorage',
  'America/Los_Angeles',
  'America/Denver',
  'America/Chicago',
  'America/New_York',
  'America/Sao_Paulo',
  'Europe/London',
  'Europe/Paris',
  'Europe/Berlin',
  'Europe/Istanbul',
  'Asia/Dubai',
  'Asia/Kolkata',
  'Asia/Bangkok',
  'Asia/Jakarta',
  'Asia/Singapore',
  'Asia/Makassar',
  'Asia/Shanghai',
  'Asia/Tokyo',
  'Asia/Seoul',
  'Asia/Jayapura',
  'Australia/Sydney',
  'Pacific/Auckland',
];

export function formatTimezoneOffset(tz: string, refDate: Date = new Date()): string {
  try {
    const parts = new Intl.DateTimeFormat('en-US', {
      timeZone: tz,
      timeZoneName: 'longOffset',
    }).formatToParts(refDate);
    const raw = parts.find((p) => p.type === 'timeZoneName')?.value ?? 'GMT';
    if (raw === 'GMT' || raw === 'UTC') {
      return 'UTC+00:00';
    }
    return raw.replace(/^GMT/, 'UTC');
  } catch {
    return 'UTC+00:00';
  }
}

export function parseOffsetMinutes(offsetStr: string): number {
  const match = offsetStr.match(/^UTC([+-])(\d{2}):(\d{2})$/);
  if (!match) return 0;
  const sign = match[1] === '-' ? -1 : 1;
  return sign * (Number.parseInt(match[2], 10) * 60 + Number.parseInt(match[3], 10));
}

export function getTimezoneCommonName(tz: string): string {
  if (tz === 'UTC' || tz === 'Etc/UTC' || tz === 'Etc/GMT') {
    return 'Coordinated Universal Time';
  }
  const segments = tz.split('/');
  const city = (segments[segments.length - 1] || tz).replace(/_/g, ' ');
  return `${city} Time`;
}

export function formatTimezoneBadge(tz: string = DEFAULT_TIMEZONE): string {
  const safeTz = tz?.trim() || DEFAULT_TIMEZONE;
  const common = safeTz === 'UTC' || safeTz === 'Etc/UTC' ? 'UTC' : getTimezoneCommonName(safeTz);
  const offset = formatTimezoneOffset(safeTz);
  return `${common} (${offset})`;
}

export function formatPanelDateTime(
  iso: string | null | undefined,
  tz: string = DEFAULT_TIMEZONE,
): string {
  if (!iso) return '—';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const safeTz = tz?.trim() || DEFAULT_TIMEZONE;
  try {
    const formatted = new Intl.DateTimeFormat('en-US', {
      timeZone: safeTz,
      dateStyle: 'medium',
      timeStyle: 'short',
      hour12: false,
    }).format(date);
    const offset = formatTimezoneOffset(safeTz, date);
    return `${formatted} (${offset})`;
  } catch {
    return date.toISOString();
  }
}

export function detectBrowserTimezone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || DEFAULT_TIMEZONE;
  } catch {
    return DEFAULT_TIMEZONE;
  }
}

let cachedOptions: TimezoneOption[] | null = null;

export function getAllTimezoneOptions(): TimezoneOption[] {
  if (cachedOptions) return cachedOptions;

  const intlAny = Intl as unknown as {
    supportedValuesOf?: (key: string) => string[];
  };
  const supported = intlAny.supportedValuesOf?.('timeZone') ?? FALLBACK_TIMEZONES;
  const uniqueIds = Array.from(new Set(['UTC', DEFAULT_TIMEZONE, ...supported]));
  const now = new Date();

  cachedOptions = uniqueIds
    .map((id) => {
      const offset = formatTimezoneOffset(id, now);
      const offsetMinutes = parseOffsetMinutes(offset);
      const commonName = getTimezoneCommonName(id);
      const label = `(${offset}) ${commonName} — ${id}`;
      return {
        id,
        label,
        commonName,
        offset,
        offsetMinutes,
        searchText: `${id} ${commonName} ${offset}`.toLowerCase(),
      };
    })
    .sort((a, b) => a.offsetMinutes - b.offsetMinutes || a.commonName.localeCompare(b.commonName));

  return cachedOptions;
}
