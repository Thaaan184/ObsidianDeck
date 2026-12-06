import { AlertTriangle, CheckCircle2, CirclePause, PowerOff } from 'lucide-react';

export type BadgeTone = 'ok' | 'warn' | 'danger' | 'neutral';

interface StatusBadgeProps {
  tone: BadgeTone;
  label: string;
}

const toneStyles: Record<BadgeTone, string> = {
  ok: 'bg-[var(--accent-tint)] text-[var(--accent-text)]',
  warn: 'bg-[var(--warn-tint)] text-[var(--warn-text)]',
  danger: 'bg-[var(--danger-tint)] text-[var(--danger-text)]',
  neutral: 'bg-[var(--tabs-bar-bg)] text-[var(--text-muted)]',
};

export function StatusBadge({ tone, label }: StatusBadgeProps) {
  const Icon =
    tone === 'ok'
      ? CheckCircle2
      : tone === 'warn'
        ? CirclePause
        : tone === 'danger'
          ? AlertTriangle
          : PowerOff;

  return (
    <span
      className={`inline-flex items-center gap-1.5 rounded-[5px] px-2 py-0.5 text-[11.5px] font-semibold tracking-[-0.01em] ${toneStyles[tone]}`}
    >
      <Icon size={12} aria-hidden="true" />
      <span>{label}</span>
    </span>
  );
}
