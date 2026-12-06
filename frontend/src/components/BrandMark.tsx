interface BrandMarkProps {
  compact?: boolean;
}

export function BrandMark({ compact = false }: BrandMarkProps) {
  return (
    <span className="inline-flex items-center gap-2.5 select-none">
      <svg
        width="28"
        height="28"
        viewBox="0 0 28 28"
        fill="none"
        aria-hidden="true"
        className="shrink-0"
      >
        <path
          d="M14 2.25L24.5 8.25V19.75L14 25.75L3.5 19.75V8.25L14 2.25Z"
          fill="var(--bg-elevated)"
          stroke="var(--ring-hover)"
          strokeWidth="1.5"
        />
        <path d="M14 2.25L24.5 8.25L14 14L3.5 8.25L14 2.25Z" fill="var(--accent-tint)" />
        <path
          d="M14 14V25.75M14 14L24.5 8.25M14 14L3.5 8.25"
          stroke="var(--accent-text)"
          strokeWidth="1.6"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
      {!compact && (
        <span className="text-[15px] font-bold tracking-[-0.02em] text-[var(--text-primary)]">
          ObsidianDeck
        </span>
      )}
    </span>
  );
}
