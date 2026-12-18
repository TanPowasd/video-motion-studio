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
  onReset,
}) => {
  const [editing, setEditing] = useState(false);
  const [scrubbing, setScrubbing] = useState(false);
  const [draft, setDraft] = useState('');
  const inputRef = useRef<HTMLInputElement | null>(null);

  const dragRef = useRef<{
    startX: number;
    startVal: number;
    moved: boolean;
  } | null>(null);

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

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (editing || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = { startX: e.clientX, startVal: value, moved: false };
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
    if (next !== value) onChange(next);
  };

  const handlePointerUp = () => {
    const drag = dragRef.current;
    dragRef.current = null;
    setScrubbing(false);
    if (drag && !drag.moved) {
      setDraft(String(value));
      setEditing(true);
    }
  };

  const handleDoubleClick = (e: React.MouseEvent) => {
    e.stopPropagation();
    setEditing(false);
    if (onReset) {
      onReset();
    } else if (defaultValue !== undefined) {
      onChange(defaultValue);
    }
  };

  const commitDraft = () => {
    setEditing(false);
    const parsed = Number(draft.trim());
    if (Number.isFinite(parsed)) {
      onChange(clampAndRound(parsed));
    }
  };

  const fillPct =
    min !== undefined && max !== undefined && max > min
      ? Math.max(0, Math.min(100, ((value - min) / (max - min)) * 100))
      : null;

  const modified =
    isModified ?? (defaultValue !== undefined && Math.abs(value - defaultValue) > 1e-4);

  return (
    <div
      className={`scrub-pill ${scrubbing ? 'scrubbing' : ''} ${editing ? 'editing' : ''}`}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      onPointerCancel={handlePointerUp}
      onDoubleClick={handleDoubleClick}
      title={`${label ? `${label} · ` : ''}Drag to scrub · Shift = 0.1× fine · Click to type · Double-click to reset`}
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
          {modified && <span className="scrub-dot" title="Modified from default" />}
          <span className="scrub-value mono">
            {value.toFixed(inferredPrecision)}
            {unit}
          </span>
        </span>
      )}
    </div>
  );
};
