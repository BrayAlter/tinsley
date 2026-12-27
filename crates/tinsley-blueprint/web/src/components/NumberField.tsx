import { useEffect, useRef, useState } from 'react';
import { cx } from '../format';

export interface NumberFieldProps {
  id?: string;
  value: number | null;
  onChange: (value: number | null) => void;
  allowEmpty?: boolean;
  min?: number;
  max?: number;
  integer?: boolean;
  placeholder?: string;
  ariaLabel?: string;
  className?: string;
  disabled?: boolean;
  size?: 'sm' | 'md';
  presets?: number[];
  presetLabel?: string;
}

/**
 * Controlled numeric input that tolerates intermediate text ("", "1.", "0.0")
 * while emitting only finite numbers. External value changes (presets, resets,
 * server reloads) resynchronise the visible text.
 */
export function NumberField({
  id,
  value,
  onChange,
  allowEmpty = false,
  min,
  max,
  integer = false,
  placeholder,
  ariaLabel,
  className,
  disabled,
  size = 'md',
  presets,
  presetLabel,
}: NumberFieldProps) {
  const [raw, setRaw] = useState<string>(value === null || value === undefined ? '' : String(value));
  const lastEmitted = useRef<number | null>(value);
  const allowNegative = min !== undefined && min < 0;

  useEffect(() => {
    if (value !== lastEmitted.current) {
      lastEmitted.current = value;
      setRaw(value === null || value === undefined ? '' : String(value));
    }
  }, [value]);

  const emit = (next: number | null) => {
    lastEmitted.current = next;
    onChange(next);
  };

  const handleChange = (text: string) => {
    if (integer) {
      let cleaned = text.replace(allowNegative ? /[^\d-]/g : /[^\d]/g, '');
      if (allowNegative) cleaned = cleaned.replace(/(?!^)-/g, '');
      setRaw(cleaned);
      if (cleaned === '' || cleaned === '-') {
        if (allowEmpty && cleaned === '') emit(null);
        return;
      }
      const n = Number(cleaned);
      if (Number.isFinite(n) && Number.isInteger(n)) emit(clamp(n));
      return;
    }
    setRaw(text);
    const trimmed = text.trim();
    if (trimmed === '') {
      if (allowEmpty) emit(null);
      return;
    }
    const n = Number(trimmed);
    if (Number.isFinite(n)) emit(clamp(n));
  };

  const clamp = (n: number): number => {
    let out = n;
    if (min !== undefined) out = Math.max(min, out);
    if (max !== undefined) out = Math.min(max, out);
    return out;
  };

  const handleBlur = () => {
    const trimmed = raw.trim();
    if (trimmed === '' || trimmed === '-') {
      if (allowEmpty) {
        setRaw('');
        if (lastEmitted.current !== null) emit(null);
        return;
      }
      const fallback = clamp(min ?? 0);
      setRaw(String(fallback));
      emit(fallback);
      return;
    }
    let n = Number(trimmed);
    if (!Number.isFinite(n)) {
      const fallback = lastEmitted.current ?? (allowEmpty ? null : clamp(min ?? 0));
      setRaw(fallback === null ? '' : String(fallback));
      return;
    }
    if (integer) n = Math.round(n);
    n = clamp(n);
    setRaw(String(n));
    if (n !== lastEmitted.current) emit(n);
  };

  const invalid =
    raw.trim() === ''
      ? !allowEmpty
      : !Number.isFinite(Number(raw)) ||
        (integer && !Number.isInteger(Number(raw))) ||
        (max !== undefined && Number(raw) > max) ||
        (min !== undefined && Number(raw) < min);

  const input = (
    <input
      id={id}
      className={cx('input', size === 'sm' && 'input-sm', 'num-input', invalid && 'is-invalid', className)}
      type="text"
      inputMode={integer ? 'numeric' : 'decimal'}
      autoComplete="off"
      spellCheck={false}
      value={raw}
      placeholder={placeholder}
      aria-label={ariaLabel}
      aria-invalid={invalid || undefined}
      disabled={disabled}
      onChange={(e) => handleChange(e.target.value)}
      onBlur={handleBlur}
    />
  );

  if (!presets || presets.length === 0) return input;

  return (
    <div className={cx('numfield', size === 'sm' && 'numfield-sm')}>
      {input}
      <div className="numfield-presets" role="group" aria-label={presetLabel ?? 'Quick presets'}>
        {presets.map((p) => (
          <button
            key={p}
            type="button"
            className={cx('preset-btn', value === p && 'is-active')}
            aria-pressed={value === p}
            disabled={disabled}
            onClick={() => {
              const next = clamp(p);
              setRaw(String(next));
              emit(next);
            }}
          >
            {p}
          </button>
        ))}
      </div>
    </div>
  );
}
