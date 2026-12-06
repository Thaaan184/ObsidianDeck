import { useId } from 'react';
import { motion } from 'motion/react';

export interface SegmentedTabItem<T extends string> {
  id: T;
  label: string;
  count?: number;
}

interface SegmentedTabsProps<T extends string> {
  items: SegmentedTabItem<T>[];
  value: T;
  onChange: (next: T) => void;
  ariaLabel: string;
}

export function SegmentedTabs<T extends string>({
  items,
  value,
  onChange,
  ariaLabel,
}: SegmentedTabsProps<T>) {
  const layoutGroupId = useId();

  return (
    <div
      role="tablist"
      aria-label={ariaLabel}
      className="inline-flex flex-wrap items-center gap-1 rounded-[10px] bg-[var(--tabs-bar-bg)] p-1 shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
    >
      {items.map((item) => {
        const active = item.id === value;
        return (
          <button
            key={item.id}
            type="button"
            role="tab"
            aria-selected={active}
            onClick={() => onChange(item.id)}
            className={`relative inline-flex min-h-[44px] sm:min-h-[32px] items-center gap-1.5 rounded-[7px] px-3 text-[13px] font-[550] transition-colors duration-150 ${
              active ? 'text-[var(--text-primary)]' : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
            }`}
          >
            {active && (
              <motion.span
                layoutId={`tab-pill-${layoutGroupId}`}
                transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }}
                className="absolute inset-0 rounded-[7px] bg-[var(--tabs-pill-bg)] shadow-[var(--tabs-pill-shadow)]"
              />
            )}
            <span className="relative z-10">{item.label}</span>
            {typeof item.count === 'number' && (
              <span className="font-mono-tabular relative z-10 text-[11px] opacity-75">
                {item.count}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
