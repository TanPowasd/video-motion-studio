import React, { useRef, useState } from 'react';
import { ChevronDownIcon, ChevronRightIcon } from './Icons';

interface SplitHandleProps {
  orientation: 'vertical' | 'horizontal';
  onDelta: (deltaPx: number) => void;
  onReset: () => void;
  onCollapse: () => void;
  onDraggingChange?: (dragging: boolean) => void;
  collapseTitle: string;
}

export const SplitHandle: React.FC<SplitHandleProps> = ({
  orientation,
  onDelta,
  onReset,
  onCollapse,
  onDraggingChange,
  collapseTitle,
}) => {
  const [dragging, setDragging] = useState(false);
  const lastPosRef = useRef<number | null>(null);

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if ((e.target as HTMLElement).closest('.split-collapse-btn')) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    lastPosRef.current = orientation === 'vertical' ? e.clientX : e.clientY;
    setDragging(true);
    onDraggingChange?.(true);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (lastPosRef.current === null) return;
    const current = orientation === 'vertical' ? e.clientX : e.clientY;
    const delta = current - lastPosRef.current;
    if (delta !== 0) {
      lastPosRef.current = current;
      onDelta(delta);
    }
  };

  const handlePointerUp = () => {
    if (lastPosRef.current === null) return;
    lastPosRef.current = null;
    setDragging(false);
    onDraggingChange?.(false);
  };

  return (
    <div
      className={`split-handle ${orientation} ${dragging ? 'dragging' : ''}`}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      onPointerCancel={handlePointerUp}
      onDoubleClick={onReset}
      role="separator"
      aria-orientation={orientation}
      title="Drag to resize · Double-click to reset"
    >
      <span className="split-pill" />
      <button
        type="button"
        className="split-collapse-btn"
        onClick={(e) => {
          e.stopPropagation();
          onCollapse();
        }}
        title={collapseTitle}
        aria-label={collapseTitle}
      >
        {orientation === 'vertical' ? (
          <ChevronRightIcon size={11} />
        ) : (
          <ChevronDownIcon size={11} />
        )}
      </button>
    </div>
  );
};
