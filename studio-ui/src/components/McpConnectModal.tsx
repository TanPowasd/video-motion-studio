import React, { useState } from 'react';
import { CloseIcon, LockIcon, UnlockIcon } from './Icons';

interface McpConnectModalProps {
  open: boolean;
  projectPath: string;
  entryFile: string;
  agentOnHold: boolean;
  onToggleHold: () => void;
  onClose: () => void;
}

export const McpConnectModal: React.FC<McpConnectModalProps> = ({
  open,
  projectPath,
  entryFile,
  agentOnHold,
  onToggleHold,
  onClose,
}) => {
  const [copiedConfig, setCopiedConfig] = useState(false);
  const [copiedPath, setCopiedPath] = useState(false);

  if (!open) return null;

  const mcpJson = JSON.stringify(
    {
      mcpServers: {
        vmotion: {
          command: 'vmotion',
          args: ['mcp'],
        },
      },
    },
    null,
    2,
  );

  const copyText = (text: string, which: 'cfg' | 'path') => {
    void navigator.clipboard?.writeText(text).then(() => {
      if (which === 'cfg') {
        setCopiedConfig(true);
        window.setTimeout(() => setCopiedConfig(false), 1800);
      } else {
        setCopiedPath(true);
        window.setTimeout(() => setCopiedPath(false), 1800);
      }
    });
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" style={{ width: 'min(640px, 92vw)' }} onClick={(e) => e.stopPropagation()}>
        <div className="modal-head">
          <div>
            <strong style={{ fontSize: 14, color: 'var(--text-primary)' }}>连接外部 AI / MCP</strong>
            <div className="card-sub">本软件不内置大模型；把下面配置贴到 Claude / Cursor / Antigravity 即可协同创作</div>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="关闭">
            <CloseIcon size={15} />
          </button>
        </div>

        <div className="modal-body">
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            <div className="field-row">
              <strong style={{ fontSize: 12.5, color: 'var(--text-primary)' }}>1. 当前工程路径（可直接发给 AI）</strong>
              <button type="button" className="pill-btn cyan" onClick={() => copyText(projectPath, 'path')}>
                {copiedPath ? '已复制路径' : '复制路径'}
              </button>
            </div>
            <div
              className="mono"
              style={{
                padding: '9px 12px',
                borderRadius: 'var(--radius-sm)',
                background: 'var(--bg-input)',
                border: '1px solid var(--border)',
                color: 'var(--text-primary)',
                fontSize: 12,
                wordBreak: 'break-all',
                userSelect: 'text',
              }}
            >
              {projectPath} ({entryFile})
            </div>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            <div className="field-row">
              <strong style={{ fontSize: 12.5, color: 'var(--text-primary)' }}>2. MCP 客户端配置（15 工具精简版 · 3.8 KB）</strong>
              <button type="button" className="pill-btn primary" onClick={() => copyText(mcpJson, 'cfg')}>
                {copiedConfig ? '已复制配置' : '复制 MCP 配置'}
              </button>
            </div>
            <pre
              className="mono"
              style={{
                margin: 0,
                padding: '12px 14px',
                borderRadius: 'var(--radius-sm)',
                background: 'var(--bg-input)',
                border: '1px solid var(--border)',
                color: 'var(--text-primary)',
                fontSize: 12,
                lineHeight: 1.55,
                userSelect: 'text',
              }}
            >
              {mcpJson}
            </pre>
          </div>

          <div
            className="field-row"
            style={{
              padding: '10px 12px',
              borderRadius: 'var(--radius-sm)',
              background: 'var(--bg-elevated)',
              border: '1px solid var(--border)',
            }}
          >
            <div>
              <strong style={{ fontSize: 12.5, color: 'var(--text-primary)' }}>
                {agentOnHold ? '当前已锁定：外部 AI 修改已暂停' : '当前已开放：允许外部 AI 写入本工程'}
              </strong>
              <div className="card-sub">手动精调期间可暂时锁定，防止外部 Agent 覆盖你的改动</div>
            </div>
            <button
              type="button"
              className={`pill-btn ${agentOnHold ? 'primary' : ''}`}
              onClick={onToggleHold}
            >
              {agentOnHold ? <UnlockIcon size={12} /> : <LockIcon size={12} />}
              <span>{agentOnHold ? '恢复 AI 写入' : '暂停 AI 写入'}</span>
            </button>
          </div>
        </div>

        <div className="modal-foot">
          <button type="button" className="pill-btn" onClick={onClose}>
            完成
          </button>
        </div>
      </div>
    </div>
  );
};
