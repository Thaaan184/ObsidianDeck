import { useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { AnimatePresence, motion } from 'motion/react';

interface CopyButtonProps {
  value: string;
  label?: string;
  compact?: boolean;
}

export function CopyButton({ value, label, compact = false }: CopyButtonProps) {
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      // Clipboard unavailable
    }
  };

  return (
    <button
      type="button"
      onClick={() => void handleCopy()}
      aria-label={copied ? 'Copied to clipboard' : label ?? `Copy ${value}`}
      className="inline-flex min-h-[44px] sm:min-h-[30px] items-center gap-1.5 rounded-[7px] bg-[var(--bg-elevated)] px-2.5 text-[12px] font-[550] text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] transition-[color,box-shadow] duration-150 hover:text-[var(--text-primary)] hover:shadow-[inset_0_0_0_1px_var(--ring-hover)]"
    >
      <AnimatePresence mode="wait" initial={false}>
        {copied ? (
          <motion.span
            key="check"
            initial={{ scale: 0.75, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            exit={{ scale: 0.75, opacity: 0 }}
            transition={{ duration: 0.14 }}
            className="inline-flex items-center gap-1 text-[var(--accent-text)]"
          >
            <Check size={13} aria-hidden="true" />
            {!compact && <span>Copied</span>}
          </motion.span>
        ) : (
          <motion.span
            key="copy"
            initial={{ scale: 0.75, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            exit={{ scale: 0.75, opacity: 0 }}
            transition={{ duration: 0.14 }}
            className="inline-flex items-center gap-1.5"
          >
            <Copy size={13} aria-hidden="true" />
            {!compact && <span>{label ?? 'Copy'}</span>}
          </motion.span>
        )}
      </AnimatePresence>
    </button>
  );
}
