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
      <div className="card-collapse-head" role="button" tabIndex={0} onClick={() => setOpen((v) => !v)} onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          setOpen((v) => !v);
        }
      }}>
        <span className="card-collapse-title">
          <span className={`card-chevron ${open ? 'open' : ''}`}>
            <ChevronRightIcon size={12} />
          </span>
          <span>{title}</span>
        </span>
        {right && (
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }} onClick={(e) => e.stopPropagation()}>
            {right}
          </div>
        )}
      </div>
      {open && <div className="card-collapse-body">{children}</div>}
    </div>
  );
};
