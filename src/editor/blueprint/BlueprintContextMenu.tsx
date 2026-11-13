import React, { useEffect, useMemo, useRef, useState } from 'react';
import type { Scene } from '../../core/model.js';
import type { BlueprintDocument, BlueprintGraph } from '../../core/blueprint/index.js';
import { Icon } from '../Icons.js';
import {
  buildBlueprintContextActions,
  headerToneClass,
  pinColorVar,
  pinTypeLabel,
  type BlueprintPaletteAction,
  type ContextMenuState,
} from './ui-model.js';

export interface BlueprintContextMenuProps {
  menu: ContextMenuState;
  doc: BlueprintDocument;
  activeGraph: BlueprintGraph;
  snapshotFiles: Record<string, string>;
  scenes: Scene[];
  onSelectAction: (action: BlueprintPaletteAction) => void;
  onClose: () => void;
}

export function BlueprintContextMenu({
  menu,
  doc,
  activeGraph,
  snapshotFiles,
  scenes,
  onSelectAction,
  onClose,
}: BlueprintContextMenuProps) {
  const [query, setQuery] = useState('');
  const [contextSensitive, setContextSensitive] = useState(true);
  const [activeIdx, setActiveIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
    const handleOutside = (e: PointerEvent) => {
      if (!menuRef.current?.contains(e.target as Node)) onClose();
    };
    const handleEsc = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('pointerdown', handleOutside, true);
    window.addEventListener('keydown', handleEsc, true);
    return () => {
      window.removeEventListener('pointerdown', handleOutside, true);
      window.removeEventListener('keydown', handleEsc, true);
    };
  }, [onClose]);

  const actions = useMemo(
    () =>
      buildBlueprintContextActions(doc, activeGraph, snapshotFiles, {
        query,
        contextSensitive,
        fromPin: menu.fromPin,
        scenes,
      }),
    [doc, activeGraph, snapshotFiles, scenes, query, contextSensitive, menu.fromPin],
  );

  useEffect(() => {
    setActiveIdx(0);
  }, [query, contextSensitive]);

  const clampedLeft = Math.max(12, Math.min(menu.screenX, window.innerWidth - 360));
  const clampedTop = Math.max(56, Math.min(menu.screenY, window.innerHeight - 440));

  let lastCategory = '';

  return (
    <div
      ref={menuRef}
      className="bp-context-menu"
      role="dialog"
      aria-label="蓝图可执行操作搜索"
      style={{ left: `${clampedLeft}px`, top: `${clampedTop}px` }}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          setActiveIdx((i) => Math.min(Math.max(0, actions.length - 1), i + 1));
        } else if (e.key === 'ArrowUp') {
          e.preventDefault();
          setActiveIdx((i) => Math.max(0, i - 1));
        } else if (e.key === 'Enter' && actions[activeIdx]) {
          e.preventDefault();
          onSelectAction(actions[activeIdx]);
        }
      }}
    >
      <header className="bp-ctx-header">
        <div className="bp-ctx-title-row">
          <strong>此蓝图可执行的操作</strong>
          <label className="bp-ctx-sensitive">
            <input
              type="checkbox"
              checked={contextSensitive}
              onChange={(e) => setContextSensitive(e.target.checked)}
            />
            <span>情境关联过滤</span>
          </label>
        </div>
        {menu.fromPin && (
          <div className="bp-ctx-pin-hint">
            <span
              className="bp-ctx-pin-dot"
              style={{ background: pinColorVar(menu.fromPin.pinType) }}
            />
            <span>
              {menu.fromPin.direction === 'out' ? '自输出引脚拖出' : '向输入引脚接入'} ·{' '}
              {pinTypeLabel(menu.fromPin.pinType, menu.fromPin.isArray)}
            </span>
          </div>
        )}
        <label className="bp-ctx-search">
          <Icon name="search" size={14} />
          <input
            ref={inputRef}
            type="text"
            value={query}
            placeholder="搜索片段拆分、AI 要求节点、动效预设、运镜、滤镜、转场、变量…"
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
      </header>

      <div className="bp-ctx-list" role="listbox">
        {actions.length === 0 ? (
          <div className="bp-ctx-empty">
            没有匹配的蓝图节点{menu.fromPin && contextSensitive ? '（可取消勾选「情境关联过滤」查看全部）' : ''}
          </div>
        ) : (
          actions.map((item, idx) => {
            const showCategory = item.category !== lastCategory;
            lastCategory = item.category;
            return (
              <React.Fragment key={item.id}>
                {showCategory && <div className="bp-ctx-cat">{item.category}</div>}
                <button
                  type="button"
                  role="option"
                  aria-selected={idx === activeIdx}
                  className={`bp-ctx-item ${idx === activeIdx ? 'active' : ''}`}
                  onPointerMove={() => setActiveIdx(idx)}
                  onClick={() => onSelectAction(item)}
                >
                  <span className={`bp-ctx-tone ${headerToneClass(item.headerTone)}`} />
                  <span className="bp-ctx-item-text">
                    <span className="bp-ctx-item-title">{item.title}</span>
                    {item.subtitle && <span className="bp-ctx-item-sub">{item.subtitle}</span>}
                  </span>
                  {item.autoConnectPin && (
                    <span className="bp-ctx-autoconnect">自动连线</span>
                  )}
                </button>
              </React.Fragment>
            );
          })
        )}
      </div>
    </div>
  );
}
