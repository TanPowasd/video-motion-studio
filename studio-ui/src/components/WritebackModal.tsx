import React, { useEffect, useState } from 'react';
import type { WritebackPlan } from '../ipc/types';
import { CloseIcon, DiffIcon } from './Icons';

interface WritebackModalProps {
  open: boolean;
  plan: WritebackPlan | null;
  loading: boolean;
  onClose: () => void;
  onApply: (itemIds: string[]) => void;
}

export const WritebackModal: React.FC<WritebackModalProps> = ({
  open,
  plan,
  loading,
  onClose,
  onApply,
}) => {
  const [selected, setSelected] = useState<Set<string>>(new Set());

  useEffect(() => {
    if (!plan) return;
    setSelected(new Set(plan.items.filter((i) => i.status === 'apply').map((i) => i.id)));
  }, [plan]);

  if (!open) return null;

  const toggle = (id: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const diffLines = (plan?.unifiedDiff ?? '').split('\n');

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true" aria-label="源码字面量写回审阅">
        <div className="modal-header">
          <div className="modal-title">
            <DiffIcon size={15} />
            <span>源码字面量写回审阅 (oxc AST)</span>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="关闭">
            <CloseIcon size={14} />
          </button>
        </div>

        <div className="modal-body">
          {loading || !plan ? (
            <div className="card-sub">正在计算 AST 源码写回计划…</div>
          ) : (
            <>
              <div className="card" style={{ border: '1px solid var(--border-subtle)', borderRadius: 3 }}>
                <div className="card-title">
                  <span>待写回微调项 ({plan.items.length})</span>
                  <span className="card-sub">字面量直接写回源码，动态表达式将安全保留在 overrides.json</span>
                </div>
                {plan.items.length === 0 ? (
                  <div className="card-sub">当前没有待写回的可视化微调。</div>
                ) : (
                  plan.items.map((item) => {
                    const isApply = item.status === 'apply';
                    return (
                      <div
                        key={item.id}
                        className="field-row"
                        style={{
                          padding: '5px 7px',
                          background: 'var(--bg-input)',
                          borderRadius: 'var(--radius-xs)',
                          border: '1px solid var(--border)',
                        }}
                      >
                        <label style={{ display: 'inline-flex', alignItems: 'center', gap: 7, cursor: isApply ? 'pointer' : 'default' }}>
                          <input
                            type="checkbox"
                            disabled={!isApply}
                            checked={selected.has(item.id)}
                            onChange={() => toggle(item.id)}
                          />
                          <span className="mono">{item.nodeId}.{item.prop}</span>
                          <span className="mono card-sub">({item.file}:{item.line})</span>
                        </label>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                          <span className="mono card-sub">
                            {item.oldExpr} → <strong style={{ color: 'var(--accent-ai-text)' }}>{item.newLiteral}</strong>
                          </span>
                          <span className={`tag ${isApply ? 'green' : 'amber'}`} title={item.reason}>
                            {isApply ? '可写回' : '动态跳过'}
                          </span>
                        </div>
                      </div>
                    );
                  })
                )}
              </div>

              <div className="card" style={{ border: '1px solid var(--border-subtle)', borderRadius: 3 }}>
                <div className="card-title">
                  <span>Diff 变更预览</span>
                </div>
                <div className="diff-box">
                  {diffLines.map((line, idx) => {
                    const cls = line.startsWith('+') && !line.startsWith('+++')
                      ? 'add'
                      : line.startsWith('-') && !line.startsWith('---')
                        ? 'del'
                        : line.startsWith('@@')
                          ? 'hunk'
                          : '';
                    return (
                      <div key={idx} className={`diff-line ${cls}`}>
                        {line || ' '}
                      </div>
                    );
                  })}
                </div>
              </div>
            </>
          )}
        </div>

        <div className="modal-footer">
          <button type="button" className="pill-btn" onClick={onClose}>
            取消
          </button>
          <button
            type="button"
            className="pill-btn primary"
            disabled={!plan || selected.size === 0}
            onClick={() => onApply(Array.from(selected))}
          >
            确认写回 ({selected.size})
          </button>
        </div>
      </div>
    </div>
  );
};
