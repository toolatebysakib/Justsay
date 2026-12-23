import { useEffect, useState, type ReactNode } from 'react';

interface ConfirmButtonProps {
  label: string;
  confirmText: string;
  className: string;
  disabled?: boolean;
  onConfirm: () => void;
  children: ReactNode;
}

/** Asks once more in place before doing something that cannot be undone. */
export function ConfirmButton({
  label,
  confirmText,
  className,
  disabled,
  onConfirm,
  children,
}: ConfirmButtonProps) {
  const [armed, setArmed] = useState(false);

  useEffect(() => {
    if (!armed) return;
    const id = window.setTimeout(() => setArmed(false), 4000);
    return () => window.clearTimeout(id);
  }, [armed]);

  return (
    <button
      type="button"
      className={armed ? 'btn btn-sm btn-confirm' : className}
      disabled={disabled}
      title={armed ? undefined : label}
      aria-label={armed ? `${confirmText} ${label}` : label}
      onBlur={() => setArmed(false)}
      onKeyDown={(e) => {
        if (e.key === 'Escape') setArmed(false);
      }}
      onClick={() => {
        if (armed) onConfirm();
        setArmed(!armed);
      }}
    >
      {armed ? confirmText : children}
    </button>
  );
}
