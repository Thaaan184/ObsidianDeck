import type { ButtonHTMLAttributes, ReactNode } from 'react';

type Variant = 'primary' | 'secondary' | 'ghost' | 'danger';
type Size = 'sm' | 'md';

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
  size?: Size;
  loading?: boolean;
  children: ReactNode;
}

const variantClasses: Record<Variant, string> = {
  primary:
    'bg-[var(--accent)] text-[var(--accent-ink)] hover:bg-[var(--accent-hover)] font-semibold shadow-[inset_0_1px_0_0_rgba(255,255,255,0.2)]',
  secondary:
    'bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:shadow-[inset_0_0_0_1px_var(--ring-hover)] font-[550]',
  ghost:
    'bg-transparent text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--tabs-bar-bg)] font-[500]',
  danger:
    'bg-[var(--danger-fill)] text-[var(--danger-ink)] hover:opacity-90 font-semibold shadow-[inset_0_1px_0_0_rgba(255,255,255,0.16)]',
};

const sizeClasses: Record<Size, string> = {
  sm: 'min-h-[44px] sm:min-h-[34px] px-3 text-[13px]',
  md: 'min-h-[44px] sm:min-h-[38px] px-4 text-[14px]',
};

export function Button({
  variant = 'secondary',
  size = 'md',
  loading = false,
  disabled,
  className = '',
  children,
  type = 'button',
  ...rest
}: ButtonProps) {
  return (
    <button
      type={type}
      disabled={disabled || loading}
      className={`inline-flex items-center justify-center gap-2 rounded-[8px] transition-[background-color,box-shadow,opacity,transform] duration-150 ease-[var(--ease-out-expo)] active:scale-[0.985] disabled:opacity-50 disabled:active:scale-100 ${variantClasses[variant]} ${sizeClasses[size]} ${className}`}
      {...rest}
    >
      {loading && (
        <span
          aria-hidden="true"
          className="h-3.5 w-3.5 animate-spin rounded-full border-2 border-current border-t-transparent"
        />
      )}
      {children}
    </button>
  );
}
