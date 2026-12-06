import { useEffect, useId, useRef, type ReactNode } from 'react';
import { X } from 'lucide-react';
import { motion } from 'motion/react';

interface DialogProps {
  open: boolean;
  onClose: () => void;
  title: string;
  description?: string;
  closeOnBackdrop?: boolean;
  palette?: boolean;
  maxWidthClass?: string;
  children: ReactNode;
}

export function Dialog({
  open,
  onClose,
  title,
  description,
  closeOnBackdrop = true,
  palette = false,
  maxWidthClass,
  children,
}: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const pressedOutsideRef = useRef(false);

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.showModal();
    } else if (!open && dialog.open) {
      dialog.close();
    }
  }, [open]);

  const isOutside = (e: React.PointerEvent<HTMLDialogElement>, dialog: HTMLDialogElement) => {
    const rect = dialog.getBoundingClientRect();
    return (
      e.clientX < rect.left ||
      e.clientX > rect.right ||
      e.clientY < rect.top ||
      e.clientY > rect.bottom
    );
  };

  return (
    <dialog
      ref={ref}
      aria-labelledby={titleId}
      style={maxWidthClass ? { maxWidth: 'min(680px, calc(100vw - 2rem))' } : undefined}
      className={`obsidian-dialog ${palette ? 'obsidian-dialog-palette' : ''}`}
      onClose={() => onClose()}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onPointerDown={(e) => {
        if (!closeOnBackdrop || !ref.current) return;
        pressedOutsideRef.current = isOutside(e, ref.current);
      }}
      onPointerUp={(e) => {
        if (!closeOnBackdrop || !ref.current) return;
        if (pressedOutsideRef.current && isOutside(e, ref.current)) {
          onClose();
        }
        pressedOutsideRef.current = false;
      }}
    >
      {open && (
        <motion.div
          initial={{ opacity: 0, y: 6, scale: 0.985 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          transition={{ duration: 0.2, ease: [0.16, 1, 0.3, 1] }}
          className="p-5 sm:p-6"
        >
          <div className="flex items-start justify-between gap-4">
            <div>
              <h1
                id={titleId}
                className="text-[17px] font-semibold tracking-[-0.02em] text-[var(--text-primary)]"
              >
                {title}
              </h1>
              {description && (
                <p className="mt-1 text-[13px] text-[var(--text-muted)]">{description}</p>
              )}
            </div>
            <button
              type="button"
              onClick={onClose}
              aria-label="Close dialog"
              className="inline-flex min-h-[44px] min-w-[44px] sm:min-h-[32px] sm:min-w-[32px] items-center justify-center rounded-[8px] text-[var(--text-muted)] hover:bg-[var(--tabs-bar-bg)] hover:text-[var(--text-primary)]"
            >
              <X size={16} aria-hidden="true" />
            </button>
          </div>
          <div className="mt-4">{children}</div>
        </motion.div>
      )}
    </dialog>
  );
}
