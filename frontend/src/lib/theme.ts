export type ThemePreference = 'system' | 'light' | 'dark';

const STORAGE_KEY = 'obsidiandeck-color-scheme';
const THEME_EVENT = 'obsidiandeck-theme-change';

export function getThemePreference(): ThemePreference {
  try {
    const val = localStorage.getItem(STORAGE_KEY);
    if (val === 'light' || val === 'dark') {
      return val;
    }
  } catch {
    // Storage access blocked
  }
  return 'system';
}

export function getResolvedTheme(pref: ThemePreference): 'light' | 'dark' {
  if (pref === 'light' || pref === 'dark') {
    return pref;
  }
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
}

export function applyThemePreference(pref: ThemePreference): void {
  const meta = document.querySelector('meta[name="color-scheme"]');
  const content = pref === 'system' ? 'light dark' : pref;
  if (meta) {
    meta.setAttribute('content', content);
  }
  try {
    if (pref === 'system') {
      localStorage.removeItem(STORAGE_KEY);
    } else {
      localStorage.setItem(STORAGE_KEY, pref);
    }
  } catch {
    // Ignore storage errors
  }
  window.dispatchEvent(new CustomEvent(THEME_EVENT, { detail: pref }));
}

export function toggleThemeQuick(): ThemePreference {
  const currentPref = getThemePreference();
  const currentRendered = getResolvedTheme(currentPref);
  const systemScheme = window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  const target = currentRendered === 'dark' ? 'light' : 'dark';
  const nextPref: ThemePreference = target === systemScheme ? 'system' : target;
  applyThemePreference(nextPref);
  return nextPref;
}

export function subscribeThemeSync(onChange: (pref: ThemePreference) => void): () => void {
  const onSameTab = () => onChange(getThemePreference());
  const onStorage = (e: StorageEvent) => {
    if (e.key === STORAGE_KEY) {
      const next = getThemePreference();
      const meta = document.querySelector('meta[name="color-scheme"]');
      if (meta) {
        meta.setAttribute('content', next === 'system' ? 'light dark' : next);
      }
      onChange(next);
    }
  };
  const mq = window.matchMedia('(prefers-color-scheme: dark)');
  const onMedia = () => onChange(getThemePreference());

  window.addEventListener(THEME_EVENT, onSameTab);
  window.addEventListener('storage', onStorage);
  mq.addEventListener('change', onMedia);
  return () => {
    window.removeEventListener(THEME_EVENT, onSameTab);
    window.removeEventListener('storage', onStorage);
    mq.removeEventListener('change', onMedia);
  };
}
