import React, { useState } from 'react';
import { ChevronRightIcon } from './Icons';

interface CollapsibleCardProps {
  title: React.ReactNode;
  right?: React.ReactNode;
  defaultOpen?: boolean;
  children: React.ReactNode;
}

export const CollapsibleCard: React.FC<CollapsibleCardProps> = ({
  title,
  right,
  defaultOpen = true,
  children,
}) => {
  const [open, setOpen] = useState(defaultOpen);

  return (
    <div className="card collapsible">
      <div className="card-collapse-head">
        <button
          type="button"
          className="card-collapse-title"
          style={{ flex: 1, minWidth: 0, textAlign: 'left', padding: 0 }}
          aria-expanded={open}
          onClick={() => setOpen((v) => !v)}
        >
          <span className={`card-chevron ${open ? 'open' : ''}`}>
            <ChevronRightIcon size={12} />
          </span>
          <span>{title}</span>
        </button>
        {right && (
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 5, flexShrink: 0 }}>
            {right}
          </div>
        )}
      </div>
      {open && <div className="card-collapse-body">{children}</div>}
    </div>
  );
};
