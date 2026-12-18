import React from 'react';
import { KEYBINDING_GROUPS, KEYBINDINGS } from '../config/keybindings';
import { CloseIcon, HelpIcon } from './Icons';

interface ShortcutModalProps {
  open: boolean;
  onClose: () => void;
}

export const ShortcutModal: React.FC<ShortcutModalProps> = ({ open, onClose }) => {
  if (!open) return null;

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(740px, 94vw)' }}
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="快捷键速查"
      >
        <div className="modal-header">
          <div className="modal-title">
            <HelpIcon size={15} />
            <span>快捷键与直接操控速查</span>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="关闭">
            <CloseIcon size={14} />
          </button>
        </div>

        <div className="modal-body">
          <div className="shortcut-grid">
            {KEYBINDING_GROUPS.map((group) => {
              const items = KEYBINDINGS.filter((k) => k.group === group);
              return (
                <div key={group} className="shortcut-group">
                  <div className="card-title" style={{ color: 'var(--accent-ai-text)' }}>
                    <span>{group}</span>
                  </div>
                  <div>
                    {items.map((item) => (
                      <div key={item.id} className="shortcut-row">
                        <span>{item.label}</span>
                        <span className="shortcut-keys">
                          {item.keys.map((k) => (
                            <span key={k} className="kbd">
                              {k}
                            </span>
                          ))}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <div className="modal-footer">
          <button type="button" className="pill-btn primary" onClick={onClose}>
            知道了
          </button>
        </div>
      </div>
    </div>
  );
};
