import React from 'react';
import type { StudioState, ViewportTool } from '../ipc/types';
import { BoxIcon, BrushIcon, ExportIcon, FolderIcon, SparkIcon } from './Icons';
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
      ? 'Media Pool 媒体池'
      : workspace === 'motion'
        ? 'Node Pool 节点树'
        : workspace === 'music'
          ? 'Sound Bank 音色库'
          : 'Scene Outliner 场景大纲';

  return (
    <aside className="resolve-sidebar" aria-label={title}>
      <div className="resolve-sidebar-head">
        <span>{title}</span>
        <span className="mono" style={{ fontSize: 9.5, color: 'var(--text-muted)' }}>
          {workspace === 'edit'
            ? `${timeline.clips.length} clips`
            : workspace === 'motion'
              ? `${motionNodes.length} nodes`
              : workspace === 'music'
                ? `${music.channels.length} ch`
                : `${forge3d.nodes.length} obj`}
        </span>
      </div>

      <div className="resolve-sidebar-body">
        {workspace === 'edit' && (
          <>
            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>Timeline Clips 片段</span>
                <span className="mono">{timeline.clips.length}</span>
              </div>
              {timeline.clips.map((clip) => (
                <button
                  key={clip.id}
                  type="button"
                  className={`resolve-bin-item ${timeline.selectedClipId === clip.id ? 'selected' : ''}`}
                  onClick={() => onSelectClip(clip.id)}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
                    <span className="resolve-bin-thumb" style={{ background: clip.color }} />
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {clip.label}
                    </span>
                  </span>
                  <span className="mono" style={{ fontSize: 9.5, color: 'var(--text-muted)', flexShrink: 0 }}>
                    {clip.durationSec.toFixed(1)}s
                  </span>
                </button>
              ))}
            </div>

            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>Project Templates 工程模板</span>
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
                  <span className="tag mono">{p.tag}</span>
                </button>
              ))}
            </div>
          </>
        )}

        {workspace === 'motion' && (
          <>
            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>TSX Retained Nodes 节点</span>
                <span className="mono">{motionNodes.length}</span>
              </div>
              {motionNodes.map((node) => (
                <button
                  key={node.id}
                  type="button"
                  className={`resolve-bin-item ${selectedMotionNodeId === node.id ? 'selected' : ''}`}
                  onClick={() => onSelectMotionNode(node.id)}
                >
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {node.id}
                  </span>
                  <span className="tag mono">{node.kind}</span>
                </button>
              ))}
            </div>

            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>AI Canvas Inbox 指哪改哪</span>
                <span className="mono">{inbox.length}</span>
              </div>
              <div style={{ display: 'flex', gap: 4 }}>
                <button
                  type="button"
                  className="pill-btn"
                  style={{ flex: 1, justifyContent: 'center' }}
                  onClick={() => onArmViewportTool('box')}
                >
                  <BoxIcon size={11} /> Box 框选
                </button>
                <button
                  type="button"
                  className="pill-btn"
                  style={{ flex: 1, justifyContent: 'center' }}
                  onClick={() => onArmViewportTool('brush')}
                >
                  <BrushIcon size={11} /> Brush 涂抹
                </button>
              </div>
            </div>
          </>
        )}

        {workspace === 'music' && (
          <>
            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>Patterns 乐段</span>
                <span className="mono">{music.patterns.length}</span>
              </div>
              {music.patterns.map((pat) => (
                <button
                  key={pat.id}
                  type="button"
                  className={`resolve-bin-item ${music.activePatternId === pat.id ? 'selected' : ''}`}
                  onClick={() => onSelectPattern(pat.id)}
                >
                  <span>{pat.name}</span>
                  <span className="mono" style={{ fontSize: 9.5, color: 'var(--text-muted)' }}>
                    {pat.bars} bars
                  </span>
                </button>
              ))}
            </div>

            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>Instrument Channels 乐器</span>
                <span className="mono">{music.channels.length}</span>
              </div>
              {music.channels.map((ch) => (
                <div key={ch.id} className="resolve-bin-item" style={{ cursor: 'default' }}>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
                    <span className="resolve-bin-thumb" style={{ background: ch.color }} />
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {ch.name}
                    </span>
                  </span>
                  <span className="mono" style={{ fontSize: 9.5, color: 'var(--text-muted)' }}>
                    {ch.engine}
                  </span>
                </div>
              ))}
            </div>
          </>
        )}

        {workspace === 'forge3d' && (
          <>
            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>3D Hierarchy 骨骼/网格</span>
                <span className="mono">{forge3d.nodes.length}</span>
              </div>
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
                  <span className="tag mono">{node.opKind}</span>
                </button>
              ))}
            </div>

            <div className="resolve-bin-section">
              <div className="resolve-bin-label">
                <span>Blender Bridge 导出</span>
              </div>
              <button
                type="button"
                className="pill-btn primary"
                style={{ width: '100%', justifyContent: 'center' }}
                onClick={onExportBlender}
              >
                <ExportIcon size={11} /> Export .GLB + .PY
              </button>
            </div>
          </>
        )}

        <div className="resolve-bin-section" style={{ marginTop: 'auto', paddingTop: 6, borderTop: '1px solid var(--border)' }}>
          <button
            type="button"
            className="resolve-bin-item"
            onClick={() => onOpenProject()}
            title="Open local project file 打开本地工程"
          >
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
              <FolderIcon size={12} />
              <span>Open Project… 打开工程</span>
            </span>
            <SparkIcon size={11} />
          </button>
        </div>
      </div>
    </aside>
  );
};
