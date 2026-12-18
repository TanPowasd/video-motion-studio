import React, { useState } from 'react';
import type { NleOp, StudioState, ViewportTool } from '../ipc/types';
import {
  BoxIcon,
  BrushIcon,
  FilmIcon,
  FolderIcon,
  MusicNoteIcon,
  SparkIcon,
} from './Icons';

export type LeftPaneTab = 'media' | 'titles' | 'ae' | 'nodes' | 'ai';

interface MediaPoolPaneProps {
  tab: LeftPaneTab;
  compact: boolean;
  state: StudioState;
  onNleOp: (op: NleOp) => void;
  onSelectClip: (clipId: string) => void;
  onSelectMotionNode: (nodeId: string) => void;
  onArmViewportTool: (tool: ViewportTool) => void;
  onOpenMcp: () => void;
  onOpenProject: (template?: string) => void;
}

function fmtDur(sec?: number): string {
  if (!sec || !Number.isFinite(sec)) return '00:05';
  const s = Math.max(0, Math.round(sec));
  const mm = String(Math.floor(s / 60)).padStart(2, '0');
  const ss = String(s % 60).padStart(2, '0');
  return `${mm}:${ss}`;
}

export const MediaPoolPane: React.FC<MediaPoolPaneProps> = ({
  tab,
  compact,
  state,
  onNleOp,
  onSelectMotionNode,
  onArmViewportTool,
  onOpenMcp,
  onOpenProject,
}) => {
  const [query, setQuery] = useState('');
  const [titleText, setTitleText] = useState('主标题文字');

  const mediaPool = state.timeline.mediaPool ?? [];
  const filteredMedia = query.trim()
    ? mediaPool.filter((m) => m.name.toLowerCase().includes(query.trim().toLowerCase()))
    : mediaPool;

  return (
    <section className={`dr-media-pane ${compact ? 'compact' : ''}`} aria-label="媒体池工作区">
      {tab === 'media' && (
        <>
          <div className="dr-media-subbar">
            <div className="topbar-group">
              <button
                type="button"
                className="pill-btn primary"
                onClick={() => onNleOp({ op: 'import_media', autoAppend: false })}
                title="从本机导入视频 / 图片 / 音频 / LUT 到媒体池"
              >
                <FolderIcon size={11} />
                <span>导入媒体</span>
              </button>
              <button
                type="button"
                className="pill-btn"
                onClick={() => onNleOp({ op: 'import_media', autoAppend: true })}
                title="导入媒体并直接追加到时间轴"
              >
                <span>+ 导入并上轨</span>
              </button>
            </div>
            <div className="topbar-group">
              <input
                type="text"
                className="dr-search-input"
                placeholder="搜索媒体…"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
            </div>
          </div>

          <div className="dr-media-body">
            {filteredMedia.length === 0 ? (
              <div
                className="dr-media-empty"
                onClick={() => onNleOp({ op: 'import_media', autoAppend: false })}
                role="button"
                tabIndex={0}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    onNleOp({ op: 'import_media', autoAppend: false });
                  }
                }}
              >
                <div className="dr-media-empty-title">媒体池里没有片段</div>
                <div className="dr-media-empty-sub">
                  点击此处或左上角「导入媒体」添加本地视频、图片或音频以开始剪辑
                </div>
              </div>
            ) : (
              <div className="dr-media-grid">
                {filteredMedia.map((item) => (
                  <div
                    key={item.id}
                    className="dr-media-card"
                    onDoubleClick={() => onNleOp({ op: 'append_clip', mediaId: item.id })}
                    title={`${item.path} · 双击追加到时间轴`}
                  >
                    <div className="dr-media-thumb">
                      {item.kind === 'audio' ? (
                        <MusicNoteIcon size={18} />
                      ) : item.kind === 'image' ? (
                        <SparkIcon size={18} />
                      ) : (
                        <FilmIcon size={18} />
                      )}
                      <span className="mono" style={{ fontSize: 9.5, color: 'var(--text-muted)' }}>
                        {item.width && item.height ? `${item.width}×${item.height}` : item.kind.toUpperCase()}
                      </span>
                      <span className={`dr-media-kind-bar ${item.kind}`} />
                    </div>
                    <div className="dr-media-meta">
                      <span className="dr-media-name">{item.name}</span>
                      <div className="dr-media-info">
                        <span className="mono">{fmtDur(item.durationSec)}</span>
                        <button
                          type="button"
                          className="resolve-tl-tool"
                          style={{ height: 18, padding: '0 5px', fontSize: 9.5 }}
                          onClick={(e) => {
                            e.stopPropagation();
                            onNleOp({ op: 'append_clip', mediaId: item.id });
                          }}
                        >
                          + 上轨
                        </button>
                      </div>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </>
      )}

      {tab === 'titles' && (
        <>
          <div className="dr-media-subbar">
            <span style={{ fontSize: 10.5, color: 'var(--text-secondary)' }}>无代码标题、字幕与调整层</span>
          </div>
          <div className="dr-media-body" style={{ gap: 10 }}>
            <div className="card" style={{ border: '1px solid var(--border)', background: '#1e1e22' }}>
              <div className="card-title">添加字幕 / 标题</div>
              <div className="field-row">
                <input
                  type="text"
                  className="text-input"
                  value={titleText}
                  onChange={(e) => setTitleText(e.target.value)}
                  placeholder="输入字幕内容…"
                />
                <button
                  type="button"
                  className="pill-btn primary"
                  onClick={() =>
                    onNleOp({
                      op: 'add_subtitle',
                      text: titleText.trim() || '标题字幕',
                      startSec: state.transport.seconds,
                      durationSec: 3.0,
                    })
                  }
                >
                  + 添加到当前时间
                </button>
              </div>
            </div>

            <div className="card" style={{ border: '1px solid var(--border)', background: '#1e1e22' }}>
              <div className="card-title">添加全局调色 / 特效调整层</div>
              <div className="field-row">
                <span className="card-sub">在 ADJ1 轨道生成调色调整层，配合右侧检查器或调色页使用</span>
                <button
                  type="button"
                  className="pill-btn primary"
                  onClick={() =>
                    onNleOp({
                      op: 'add_adjustment',
                      label: '调色调整层',
                      startSec: state.transport.seconds,
                      durationSec: 5.0,
                    })
                  }
                >
                  + 新建调整层
                </button>
              </div>
            </div>
          </div>
        </>
      )}

      {tab === 'nodes' && (
        <>
          <div className="dr-media-subbar">
            <span style={{ fontSize: 10.5, color: 'var(--text-secondary)' }}>
              图层节点 ({state.motionNodes.length})
            </span>
            <button type="button" className="resolve-tl-tool" onClick={() => onOpenProject('tsx-pv')}>
              打开动效示例
            </button>
          </div>
          <div className="dr-media-body" style={{ gap: 2 }}>
            {state.motionNodes.length === 0 ? (
              <div className="dr-media-empty" style={{ cursor: 'default' }}>
                <div className="dr-media-empty-title">当前工程无动效节点</div>
                <div className="dr-media-empty-sub">在媒体池导入视频剪辑，或通过 AI 协同生成动效图层</div>
              </div>
            ) : (
              state.motionNodes.map((n) => (
                <button
                  key={n.id}
                  type="button"
                  className={`tree-item ${state.selectedMotionNodeId === n.id ? 'selected' : ''}`}
                  onClick={() => onSelectMotionNode(n.id)}
                >
                  <span>{n.id}</span>
                  <span className="tag">{n.kind}</span>
                </button>
              ))
            )}
          </div>
        </>
      )}

      {tab === 'ai' && (
        <>
          <div className="dr-media-subbar">
            <span style={{ fontSize: 10.5, color: 'var(--text-secondary)' }}>AI 协同 · 指哪改哪</span>
            <button type="button" className="pill-btn primary" onClick={onOpenMcp}>
              复制 MCP 配置
            </button>
          </div>
          <div className="dr-media-body" style={{ gap: 10 }}>
            <div className="card" style={{ border: '1px solid var(--border)', background: '#1e1e22' }}>
              <div className="card-title">不会写代码？直接让外部 AI 帮你做动效</div>
              <div className="card-sub">
                点上方「复制 MCP 配置」把本工程接入 Claude / Cursor / Antigravity；你负责导入视频和剪辑，复杂片头/特效直接画框交给 AI。
              </div>
              <div style={{ display: 'flex', gap: 6 }}>
                <button type="button" className="pill-btn" onClick={() => onArmViewportTool('box')}>
                  <BoxIcon size={11} /> 画面框选给 AI (B)
                </button>
                <button type="button" className="pill-btn" onClick={() => onArmViewportTool('brush')}>
                  <BrushIcon size={11} /> 画面涂抹给 AI (P)
                </button>
              </div>
            </div>
            <div className="card-sub">当前待处理 AI 批注：{state.inbox.length} 条</div>
          </div>
        </>
      )}
    </section>
  );
};
