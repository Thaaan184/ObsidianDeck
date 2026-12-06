import { useId, type InputHTMLAttributes } from 'react';

interface FormFieldProps extends InputHTMLAttributes<HTMLInputElement> {
  label: string;
  hint?: string;
  error?: string;
}

export function FormField({ label, hint, error, id, className = '', ...rest }: FormFieldProps) {
  const generatedId = useId();
  const inputId = id ?? generatedId;
  const descId = hint || error ? `${inputId}-desc` : undefined;

  return (
    <div className="space-y-1.5">
      <label
        htmlFor={inputId}
        className="block text-[13px] font-medium text-[var(--text-primary)]"
      >
        {label}
      </label>
      <input
        id={inputId}
        aria-describedby={descId}
        aria-invalid={error ? 'true' : undefined}
        className={`w-full min-h-[44px] sm:min-h-[38px] rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[14px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] transition-shadow duration-150 focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none ${className}`}
        {...rest}
      />
      {error ? (
        <p id={descId} className="text-[12px] font-medium text-[var(--danger-text)]">
          {error}
        </p>
      ) : hint ? (
        <p id={descId} className="text-[12px] text-[var(--text-muted)]">
          {hint}
        </p>
      ) : null}
    </div>
  );
}
