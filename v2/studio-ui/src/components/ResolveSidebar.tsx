import React from 'react';
import type { StudioState, ViewportTool } from '../ipc/types';
import { BoxIcon, BrushIcon, ExportIcon, FolderIcon } from './Icons';
import { SHOWCASE_PRESETS } from './TopBar';

interface ResolveSidebarProps {
  state: StudioState;
  onSelectClip: (clipId: string) => void;
  onSelectMotionNode: (nodeId: string) => void;
  onSelectForgeNode: (nodeId: string) => void;
  onSelectPattern: (patternId: string) => void;
  onOpenProject: (template?: string) => void;
  onArmViewportTool: (tool: ViewportTool) => void;
  onExportBlender: () => void;
}

export const ResolveSidebar: React.FC<ResolveSidebarProps> = ({
  state,
  onSelectClip,
  onSelectMotionNode,
  onSelectForgeNode,
  onSelectPattern,
  onOpenProject,
  onArmViewportTool,
  onExportBlender,
}) => {
  const { workspace, timeline, motionNodes, selectedMotionNodeId, music, forge3d, inbox } = state;

  const title =
    workspace === 'edit'
      ? '素材与片段'
      : workspace === 'motion'
        ? '图层节点'
        : workspace === 'music'
          ? '乐段与音色'
          : '场景层级';

  return (
    <aside className="resolve-sidebar" aria-label={title}>
      <div className="resolve-sidebar-head">
        <span>{title}</span>
        <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', fontWeight: 400 }}>
          {workspace === 'edit'
            ? timeline.clips.length
            : workspace === 'motion'
              ? motionNodes.length
              : workspace === 'music'
                ? music.channels.length
                : forge3d.nodes.length}
        </span>
      </div>

      <div className="resolve-sidebar-body">
        {workspace === 'edit' && (
          <>
            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>时间轴片段</span>
              </div>
              {timeline.clips.map((clip) => (
                <button
                  key={clip.id}
                  type="button"
                  className={`resolve-bin-item ${timeline.selectedClipId === clip.id ? 'selected' : ''}`}
                  onClick={() => onSelectClip(clip.id)}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                    <span className="resolve-bin-thumb" style={{ background: clip.color }} />
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {clip.label}
                    </span>
                  </span>
                  <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', flexShrink: 0 }}>
                    {clip.durationSec.toFixed(1)}s
                  </span>
                </button>
              ))}
            </div>

            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>快速切换示例</span>
              </div>
              {SHOWCASE_PRESETS.map((p) => (
                <button
                  key={p.template}
                  type="button"
                  className="resolve-bin-item"
                  onClick={() => onOpenProject(p.template)}
                >
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {p.title}
                  </span>
                  <span className="tag">{p.tag}</span>
                </button>
              ))}
            </div>
          </>
        )}

        {workspace === 'motion' && (
          <>
            <div className="resolve-bin-section">
              {motionNodes.map((node) => (
                <button
                  key={node.id}
                  type="button"
                  className={`resolve-bin-item ${selectedMotionNodeId === node.id ? 'selected' : ''}`}
                  style={{ paddingLeft: 9 + Math.min(3, node.depth) * 10 }}
                  onClick={() => onSelectMotionNode(node.id)}
                >
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {node.id}
                  </span>
                  <span style={{ fontSize: 11, color: 'var(--text-muted)', flexShrink: 0 }}>
                    {node.kind}
                  </span>
                </button>
              ))}
            </div>

            <div className="resolve-bin-section" style={{ paddingTop: 6, borderTop: '1px solid var(--border)' }}>
              <div className="resolve-bin-label">
                <span>画布批注给 AI</span>
                {inbox.length > 0 && <span className="tag cyan">{inbox.length}</span>}
              </div>
              <div style={{ display: 'flex', gap: 6 }}>
                <button
                  type="button"
                  className="pill-btn"
                  style={{ flex: 1, justifyContent: 'center' }}
                  onClick={() => onArmViewportTool('box')}
                >
                  <BoxIcon size={12} /> 框选
                </button>
                <button
                  type="button"
                  className="pill-btn"
                  style={{ flex: 1, justifyContent: 'center' }}
                  onClick={() => onArmViewportTool('brush')}
                >
                  <BrushIcon size={12} /> 涂抹
                </button>
              </div>
            </div>
          </>
        )}

        {workspace === 'music' && (
          <>
            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>乐段</span>
              </div>
              {music.patterns.map((pat) => (
                <button
                  key={pat.id}
                  type="button"
                  className={`resolve-bin-item ${music.activePatternId === pat.id ? 'selected' : ''}`}
                  onClick={() => onSelectPattern(pat.id)}
                >
                  <span>{pat.name}</span>
                  <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
                    {pat.bars} 小节
                  </span>
                </button>
              ))}
            </div>

            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>乐器通道</span>
              </div>
              {music.channels.map((ch) => (
                <div key={ch.id} className="resolve-bin-item" style={{ cursor: 'default' }}>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                    <span className="resolve-bin-thumb" style={{ background: ch.color }} />
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {ch.name}
                    </span>
                  </span>
                </div>
              ))}
            </div>
          </>
        )}

        {workspace === 'forge3d' && (
          <>
            <div className="resolve-bin-section">
              {forge3d.nodes.map((node) => (
                <button
                  key={node.id}
                  type="button"
                  className={`resolve-bin-item ${forge3d.selectedNodeId === node.id ? 'selected' : ''}`}
                  onClick={() => onSelectForgeNode(node.id)}
                >
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {node.name}
                  </span>
                  <span style={{ fontSize: 11, color: 'var(--text-muted)' }}>{node.opKind}</span>
                </button>
              ))}
            </div>

            <div className="resolve-bin-section">
              <button
                type="button"
                className="pill-btn primary"
                style={{ width: '100%', justifyContent: 'center' }}
                onClick={onExportBlender}
              >
                <ExportIcon size={12} /> 导出到 Blender (.glb)
              </button>
            </div>
          </>
        )}

        <div className="resolve-bin-section" style={{ marginTop: 'auto', paddingTop: 8, borderTop: '1px solid var(--border)' }}>
          <button type="button" className="resolve-bin-item" onClick={() => onOpenProject()}>
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
              <FolderIcon size={13} />
              <span>打开本地工程…</span>
            </span>
          </button>
        </div>
      </div>
    </aside>
  );
};
