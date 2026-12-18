import React, { useEffect, useRef, useState } from 'react';

interface ScrubNumberProps {
  label?: string;
  value: number;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  precision?: number;
  defaultValue?: number;
  isModified?: boolean;
  onChange: (next: number) => void;
  onCommit?: (finalVal: number) => void;
  onReset?: () => void;
}

export const ScrubNumber: React.FC<ScrubNumberProps> = ({
  label,
  value,
  min,
  max,
  step = 1,
  unit = '',
  precision,
  defaultValue,
  isModified,
  onChange,
  onCommit,
  onReset,
}) => {
  const [editing, setEditing] = useState(false);
  const [scrubbing, setScrubbing] = useState(false);
  const [draft, setDraft] = useState('');
  const [localVal, setLocalVal] = useState<number | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const lastEmitRef = useRef<number>(0);

  const dragRef = useRef<{
    startX: number;
    startVal: number;
    moved: boolean;
    latestVal: number;
  } | null>(null);

  const displayVal = localVal !== null ? localVal : value;

  const inferredPrecision =
    precision !== undefined ? precision : step < 0.1 ? 2 : step < 1 ? 1 : 0;

  const clampAndRound = (raw: number): number => {
    let v = raw;
    if (min !== undefined) v = Math.max(min, v);
    if (max !== undefined) v = Math.min(max, v);
    const factor = Math.pow(10, Math.max(0, inferredPrecision));
    return Math.round(v * factor) / factor;
  };

  useEffect(() => {
    if (editing && inputRef.current) {
      inputRef.current.focus();
      inputRef.current.select();
    }
  }, [editing]);

  const performReset = () => {
    setEditing(false);
    setLocalVal(null);
    if (onReset) {
      onReset();
    } else if (defaultValue !== undefined) {
      onChange(defaultValue);
      onCommit?.(defaultValue);
    }
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (editing || e.button !== 0) return;
    if ((e.target as HTMLElement).closest('.scrub-reset-btn')) return;
    if (e.altKey && (onReset || defaultValue !== undefined)) {
      e.preventDefault();
      performReset();
      return;
    }
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = { startX: e.clientX, startVal: displayVal, moved: false, latestVal: displayVal };
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag) return;
    const dx = e.clientX - drag.startX;
    if (!drag.moved && Math.abs(dx) < 3) return;
    drag.moved = true;
    if (!scrubbing) setScrubbing(true);

    const fine = e.shiftKey ? 0.1 : 1;
    const pixelsPerStep = step >= 10 ? 2 : step >= 1 ? 3 : 4;
    const deltaSteps = (dx / pixelsPerStep) * fine;
    const next = clampAndRound(drag.startVal + deltaSteps * step);
    if (next !== drag.latestVal) {
      drag.latestVal = next;
      setLocalVal(next);
      const now = performance.now();
      if (now - lastEmitRef.current >= 40) {
        lastEmitRef.current = now;
        onChange(next);
      }
    }
  };

  const handlePointerUp = () => {
    const drag = dragRef.current;
    dragRef.current = null;
    setScrubbing(false);
    if (!drag) return;
    if (!drag.moved) {
      setDraft(String(displayVal));
      setEditing(true);
    } else {
      setLocalVal(null);
      onChange(drag.latestVal);
      onCommit?.(drag.latestVal);
    }
  };

  const commitDraft = () => {
    setEditing(false);
    const parsed = Number(draft.trim());
    if (Number.isFinite(parsed)) {
      const next = clampAndRound(parsed);
      onChange(next);
      onCommit?.(next);
    }
  };

  const fillPct =
    min !== undefined && max !== undefined && max > min
      ? Math.max(0, Math.min(100, ((displayVal - min) / (max - min)) * 100))
      : null;

  const modified =
    isModified ?? (defaultValue !== undefined && Math.abs(displayVal - defaultValue) > 1e-4);
  const canReset = Boolean(modified && (onReset || defaultValue !== undefined));

  return (
    <div
      className={`scrub-pill ${scrubbing ? 'scrubbing' : ''} ${editing ? 'editing' : ''}`}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      onPointerCancel={handlePointerUp}
      title={`${label ? `${label} · ` : ''}左右拖动微调 · Shift 精细 · 单击输入 · Alt+点击重置`}
    >
      {fillPct !== null && !editing && (
        <div className="scrub-fill" style={{ width: `${fillPct}%` }} />
      )}

      {label && !editing && <span className="scrub-label">{label}</span>}

      {editing ? (
        <input
          ref={inputRef}
          type="text"
          inputMode="decimal"
          className="scrub-input mono"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commitDraft}
          onKeyDown={(e) => {
            if (e.key === 'Enter') commitDraft();
            else if (e.key === 'Escape') setEditing(false);
          }}
        />
      ) : (
        <span className="scrub-value-wrap">
          {modified && !canReset && <span className="scrub-dot" title="已偏离默认值" />}
          <span className="scrub-value mono">
            {displayVal.toFixed(inferredPrecision)}
            {unit}
          </span>
          {canReset && (
            <button
              type="button"
              className="scrub-reset-btn"
              title="恢复默认值 (Alt+点击)"
              aria-label="恢复默认值"
              onClick={(e) => {
                e.stopPropagation();
                performReset();
              }}
            >
              ↺
            </button>
          )}
        </span>
      )}
    </div>
  );
};
