import React from 'react';
import { CloseIcon, HelpIcon } from './Icons';

interface ShortcutModalProps {
  open: boolean;
  onClose: () => void;
}

const SECTIONS: Array<{
  title: string;
  items: Array<{ label: string; keys: string[] }>;
}> = [
  {
    title: 'Transport & NLE Shuttle 播放与穿梭',
    items: [
      { label: 'Play / Pause 播放/暂停', keys: ['Space'] },
      { label: 'Shuttle Back 倒退步进', keys: ['J'] },
      { label: 'Shuttle Pause 停止穿梭', keys: ['K'] },
      { label: 'Shuttle Play 正向播放', keys: ['L'] },
      { label: 'Step ±1 Frame 单帧步进', keys: ['←', '→'] },
      { label: 'Step ±10 Frames 十帧跳转', keys: ['Shift', '←/→'] },
    ],
  },
  {
    title: 'Viewport & Canvas Inbox 视口与指哪改哪',
    items: [
      { label: 'Select Node 选择', keys: ['V'] },
      { label: 'Box Mask 框选派单', keys: ['B'] },
      { label: 'Brush Mask 涂抹派单', keys: ['P'] },
      { label: '3D Orbit Camera 视角旋转', keys: ['O'] },
      { label: 'Quick Canvas Inbox 快速指令', keys: ['I'] },
      { label: 'Cancel Mask / Close 取消', keys: ['Esc'] },
    ],
  },
  {
    title: 'Shell & Layout 工作台布局',
    items: [
      { label: 'Command Palette 命令面板', keys: ['Ctrl', 'K'] },
      { label: 'Zen Cinema Review 沉浸审片', keys: ['Tab'] },
      { label: 'Toggle Bottom Dock 折叠底栏', keys: ['['] },
      { label: 'Toggle Inspector 折叠属性栏', keys: [']'] },
      { label: 'Timeline Zoom 时间轴缩放', keys: ['Ctrl', 'Wheel'] },
      { label: 'Shortcut Cheat-Sheet 快捷键', keys: ['?'] },
    ],
  },
  {
    title: 'Co-Edit & Direct Manipulation 协同与精调',
    items: [
      { label: 'Toggle AGENT_ON_HOLD 锁定AI', keys: ['H'] },
      { label: 'Shared Undo 协同撤销', keys: ['Ctrl', 'Z'] },
      { label: 'Shared Redo 协同重做', keys: ['Ctrl', 'Shift', 'Z'] },
      { label: 'Fine Scrub 0.1× 精细拖拽', keys: ['Shift', 'Drag'] },
      { label: 'Reset Value / Splitter 重置', keys: ['Dbl-Click'] },
    ],
  },
];

export const ShortcutModal: React.FC<ShortcutModalProps> = ({ open, onClose }) => {
  if (!open) return null;

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(680px, 100%)' }}
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="Keyboard Shortcuts"
      >
        <div className="modal-header">
          <div className="modal-title">
            <HelpIcon size={15} />
            <span>Keyboard Shortcuts · 快捷键与直接操控速查</span>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close">
            <CloseIcon size={14} />
          </button>
        </div>

        <div className="modal-body">
          <div className="shortcut-grid">
            {SECTIONS.map((sec) => (
              <div key={sec.title} className="card">
                <div className="card-title" style={{ color: 'var(--accent-cyan)' }}>
                  <span>{sec.title}</span>
                </div>
                <div>
                  {sec.items.map((item) => (
                    <div key={item.label} className="shortcut-row">
                      <span style={{ color: 'var(--text-secondary)' }}>{item.label}</span>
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
            ))}
          </div>
        </div>

        <div className="modal-footer">
          <button type="button" className="pill-btn primary" onClick={onClose}>
            Got it 知道了
          </button>
        </div>
      </div>
    </div>
  );
};
