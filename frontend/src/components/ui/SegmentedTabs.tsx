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
            className={`inline-flex min-h-[44px] sm:min-h-[32px] items-center gap-1.5 rounded-[7px] px-3 text-[13px] font-medium transition-[background-color,color,box-shadow] duration-[var(--tabs-dur)] ease-[var(--tabs-ease)] ${
              active
                ? 'bg-[var(--tabs-pill-bg)] text-[var(--text-primary)] shadow-[var(--tabs-pill-shadow)]'
                : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
            }`}
          >
            <span>{item.label}</span>
            {typeof item.count === 'number' && (
              <span className="font-mono-tabular text-[11px] opacity-75">{item.count}</span>
            )}
          </button>
        );
      })}
    </div>
  );
}
