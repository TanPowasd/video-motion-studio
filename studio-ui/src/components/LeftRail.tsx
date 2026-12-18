import React, { useState } from 'react';
import type { EditInspectorState, MediaPoolItem, NleOp, StudioState } from '../ipc/types';
import type { StudioPage } from '../config/keybindings';
import {
  CubeIcon,
  FilmIcon,
  FolderIcon,
  MusicNoteIcon,
  SparkIcon,
} from './Icons';

export const MEDIA_DRAG_MIME = 'application/x-vmotion-media';

interface LeftRailProps {
  page: StudioPage;
  state: StudioState;
  selectedAeLayerId: string | null;
  onSelectAeLayer: (layerId: string | null) => void;
  onSelectClip: (clipId: string | null) => void;
  onSelectMotionNode: (nodeId: string | null) => void;
  onSelectMusicPattern: (patternId: string) => void;
  onSelectMusicChannel: (channelId: string) => void;
  onSelectForgeNode: (nodeId: string) => void;
  onSelectForgeAnim: (animId: string) => void;
  onNleOp: (op: NleOp) => void;
  onEditPatch: (patch: Partial<EditInspectorState>) => void;
  onOpenProject: (template?: string) => void;
  onSeekFrame: (frame: number) => void;
  onJumpPage: (page: StudioPage) => void;
}

function fmtDur(sec?: number): string {
  if (!sec || !Number.isFinite(sec)) return '00:05';
  const s = Math.max(0, Math.round(sec));
  const mm = String(Math.floor(s / 60)).padStart(2, '0');
  const ss = String(s % 60).padStart(2, '0');
  return `${mm}:${ss}`;
}

const TRANSITION_PRESETS = [
  { id: 'cross_dissolve', label: '交叉叠化', desc: '平滑透明度叠化' },
  { id: 'hdr_flash', label: 'HDR 闪白', desc: '高光爆闪切镜' },
  { id: 'whip_pan', label: '甩镜模糊', desc: '高速横摇动感模糊' },
  { id: 'zoom_punch', label: '冲击缩放', desc: '卡点镜头推进' },
  { id: 'glitch_split', label: 'RGB 故障切', desc: '色差撕裂转场' },
  { id: 'diagonal_wipe', label: '激光斜切', desc: '45° 几何扫光切镜' },
];

export const LeftRail: React.FC<LeftRailProps> = ({
  page,
  state,
  selectedAeLayerId,
  onSelectAeLayer,
  onSelectClip,
  onSelectMotionNode,
  onSelectMusicPattern,
  onSelectMusicChannel,
  onSelectForgeNode,
  onSelectForgeAnim,
  onNleOp,
  onEditPatch,
  onOpenProject,
  onSeekFrame,
  onJumpPage,
}) => {
  const [editSubTab, setEditSubTab] = useState<'media' | 'titles' | 'transitions'>('media');
  const [query, setQuery] = useState('');
  const [titleText, setTitleText] = useState('主标题文字');
  const [dropActive, setDropActive] = useState(false);

  const mediaPool = state.timeline.mediaPool ?? [];
  const filteredMedia = query.trim()
    ? mediaPool.filter((m) => m.name.toLowerCase().includes(query.trim().toLowerCase()))
    : mediaPool;

  const selectedClip =
    state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId) ??
    state.timeline.clips.find((c) => c.trackId.startsWith('v') || c.trackId.startsWith('V')) ??
    null;

  const aeLayers = state.editInspector.aeLayers ?? [];

  const handleFileDrop = (e: React.DragEvent<HTMLElement>) => {
    e.preventDefault();
    setDropActive(false);
    const files = Array.from(e.dataTransfer.files ?? []);
    if (files.length === 0) return;
    const paths = files
      .map((f) => (f as File & { path?: string }).path || f.name)
      .filter(Boolean);
    onNleOp({ op: 'import_media', paths, autoAppend: false });
  };

  const handleDragStartMedia = (e: React.DragEvent, item: MediaPoolItem) => {
    e.dataTransfer.effectAllowed = 'copy';
    e.dataTransfer.setData(MEDIA_DRAG_MIME, JSON.stringify(item));
    e.dataTransfer.setData('text/plain', item.name);
  };

  const applyLookPreset = (preset: 'neutral' | 'teal_orange' | 'film_2383' | 'bleach') => {
    const g = state.editInspector.grade;
    if (preset === 'neutral') {
      onEditPatch({
        grade: { lift: [0, 0, 0], gamma: [1, 1, 1], gain: [1, 1, 1], contrast: 1, saturation: 1, temperature: 0, tint: 0 },
      });
    } else if (preset === 'teal_orange') {
      onEditPatch({
        grade: { ...g, lift: [-0.04, 0.01, 0.05], gamma: [1.02, 1.0, 0.96], gain: [1.08, 1.01, 0.92], contrast: 1.15, saturation: 1.18, temperature: 0.14, tint: -0.04 },
      });
    } else if (preset === 'film_2383') {
      onEditPatch({
        grade: { ...g, lift: [-0.02, -0.01, 0.02], gamma: [1.0, 0.99, 0.97], gain: [1.05, 1.02, 0.96], contrast: 1.22, saturation: 1.08, temperature: 0.08, tint: 0.02 },
      });
    } else {
      onEditPatch({
        grade: { ...g, lift: [-0.05, -0.05, -0.04], gamma: [0.96, 0.96, 0.98], gain: [1.14, 1.14, 1.12], contrast: 1.38, saturation: 0.55, temperature: -0.06, tint: 0 },
      });
    }
  };

  // ── 1. EDIT PAGE: Media Pool / Titles & Adjustment / Transitions ──────────
  if (page === 'edit') {
    return (
      <aside
        className={`left-rail dr-media-pane ${dropActive ? 'drop-active' : ''}`}
        aria-label="剪辑素材库"
        onDragOver={(e) => {
          if (e.dataTransfer.types.includes('Files')) {
            e.preventDefault();
            setDropActive(true);
          }
        }}
        onDragLeave={() => setDropActive(false)}
        onDrop={handleFileDrop}
      >
        <div className="rail-header">
          <div className="rail-tabs">
            <button type="button" className={`rail-tab ${editSubTab === 'media' ? 'active' : ''}`} onClick={() => setEditSubTab('media')}>
              媒体池
            </button>
            <button type="button" className={`rail-tab ${editSubTab === 'titles' ? 'active' : ''}`} onClick={() => setEditSubTab('titles')}>
              字幕与层
            </button>
            <button type="button" className={`rail-tab ${editSubTab === 'transitions' ? 'active' : ''}`} onClick={() => setEditSubTab('transitions')}>
              转场
            </button>
          </div>
          <span className="mono card-sub">{mediaPool.length}</span>
        </div>

        {editSubTab === 'media' && (
          <>
            <div className="rail-subbar">
              <button
                type="button"
                className="pill-btn primary"
                style={{ height: 22, padding: '0 8px', fontSize: 10.5 }}
                onClick={() => onNleOp({ op: 'import_media', autoAppend: false })}
                title="导入本地视频、音频或图片 (Ctrl+I)"
              >
                <FolderIcon size={11} />
                <span>导入</span>
              </button>
              <input
                type="text"
                className="dr-search-input"
                placeholder="筛选素材…"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
            </div>

            <div className="rail-body">
              {filteredMedia.length === 0 ? (
                <div
                  className="dr-media-empty"
                  onClick={() => onNleOp({ op: 'import_media', autoAppend: false })}
                  role="button"
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') onNleOp({ op: 'import_media', autoAppend: false });
                  }}
                >
                  <FolderIcon size={18} />
                  <div className="dr-media-empty-title">暂无媒体素材</div>
                  <div className="dr-media-empty-sub">点击导入，或直接从文件夹拖入视频 / 图片 / 音频</div>
                </div>
              ) : (
                <div className="dr-media-grid">
                  {filteredMedia.map((item) => (
                    <div
                      key={item.id}
                      className="dr-media-card"
                      draggable
                      onDragStart={(e) => handleDragStartMedia(e, item)}
                      onDoubleClick={() => onNleOp({ op: 'append_clip', mediaId: item.id })}
                      title={`${item.name} · 拖到时间轴指定轨道，或双击直接上轨`}
                    >
                      <div className="dr-media-thumb">
                        {item.kind === 'audio' ? (
                          <MusicNoteIcon size={16} />
                        ) : item.kind === 'image' ? (
                          <SparkIcon size={16} />
                        ) : (
                          <FilmIcon size={16} />
                        )}
                        <span className="mono" style={{ fontSize: 9, color: 'var(--text-muted)' }}>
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
                            style={{ height: 17, padding: '0 4px', fontSize: 9.5 }}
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
              <div className="card-sub" style={{ paddingTop: 2 }}>
                提示：直接拖拽卡片到下方时间轴指定轨道即可落轨
              </div>
            </div>
          </>
        )}

        {editSubTab === 'titles' && (
          <div className="rail-body">
            <div className="ae-prop-card">
              <div className="ae-prop-card-head">
                <span>新建字幕 / 标题</span>
              </div>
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
                style={{ justifyContent: 'center' }}
                onClick={() =>
                  onNleOp({
                    op: 'add_subtitle',
                    text: titleText.trim() || '标题字幕',
                    startSec: state.transport.seconds,
                    durationSec: 3.0,
                  })
                }
              >
                + 添加到当前播放头
              </button>
            </div>

            <div className="ae-prop-card">
              <div className="ae-prop-card-head">
                <span>全局调整层</span>
              </div>
              <div className="card-sub">在 ADJ 轨创建调色 / 风格化调整层，覆盖下方全部视频轨</div>
              <button
                type="button"
                className="pill-btn"
                style={{ justifyContent: 'center' }}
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
        )}

        {editSubTab === 'transitions' && (
          <div className="rail-body">
            <div className="card-sub">
              目标片段：{selectedClip ? selectedClip.label : '请先在时间轴选中视频片段'}
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
              {TRANSITION_PRESETS.map((tr) => (
                <button
                  key={tr.id}
                  type="button"
                  className="tree-item"
                  disabled={!selectedClip}
                  style={{ border: '1px solid var(--border-subtle)', borderRadius: 3, background: '#1e1e22' }}
                  onClick={() =>
                    selectedClip &&
                    onNleOp({
                      op: 'set_clip_transition',
                      clipId: selectedClip.id,
                      kind: tr.id,
                      durationSec: 0.45,
                    })
                  }
                >
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 1 }}>
                    <span style={{ color: 'var(--text-primary)' }}>{tr.label}</span>
                    <span style={{ fontSize: 9.5, color: 'var(--text-muted)' }}>{tr.desc}</span>
                  </div>
                  <span className="tag">应用</span>
                </button>
              ))}
            </div>
          </div>
        )}
      </aside>
    );
  }

  // ── 2. MOTION PAGE: Unified AE Layers + TSX Code Nodes Hierarchy ──────────
  if (page === 'motion') {
    return (
      <aside className="left-rail" aria-label="动效图层与节点大纲">
        <div className="rail-header">
          <span style={{ fontSize: 11, fontWeight: 500, color: 'var(--text-primary)' }}>图层与代码节点</span>
          <span className="mono card-sub">{aeLayers.length + state.motionNodes.length}</span>
        </div>

        <div className="rail-subbar" style={{ flexWrap: 'wrap' }}>
          <button
            type="button"
            className="resolve-tl-tool active-soft"
            onClick={() =>
              onNleOp({
                op: 'add_ae_layer',
                kind: 'text',
                text: 'AE 动态标题',
                startSec: state.transport.seconds,
                durationSec: 4.0,
              })
            }
          >
            + 文字
          </button>
          <button
            type="button"
            className="resolve-tl-tool"
            onClick={() =>
              onNleOp({
                op: 'add_ae_layer',
                kind: 'shape',
                shape: 'swiss_sparkle',
                startSec: state.transport.seconds,
                durationSec: 4.0,
              })
            }
          >
            + 形状
          </button>
          <button
            type="button"
            className="resolve-tl-tool"
            onClick={() =>
              onNleOp({
                op: 'add_ae_layer',
                kind: 'glass',
                startSec: state.transport.seconds,
                durationSec: 4.0,
              })
            }
          >
            + 毛玻璃
          </button>
        </div>

        <div className="rail-body">
          <div className="rail-section-label">
            <span>AE 可视化合成层</span>
            <span className="mono">{aeLayers.length}</span>
          </div>
          {aeLayers.length === 0 ? (
            <div className="card-sub" style={{ padding: '4px 2px' }}>
              点击上方按钮新建文字、几何形状或毛玻璃图层
            </div>
          ) : (
            <div className="ae-layer-list">
              {aeLayers.map((layer) => (
                <div
                  key={layer.id}
                  className={`ae-layer-row ${selectedAeLayerId === layer.id ? 'selected' : ''}`}
                  onClick={() => {
                    onSelectAeLayer(layer.id);
                    onSelectMotionNode(null);
                  }}
                >
                  <button
                    type="button"
                    className={`ae-eye-btn ${layer.enabled ? 'on' : ''}`}
                    title={layer.enabled ? '隐藏图层' : '显示图层'}
                    onClick={(e) => {
                      e.stopPropagation();
                      onNleOp({
                        op: 'update_ae_layer',
                        layerId: layer.id,
                        patch: { enabled: !layer.enabled },
                        timeSec: state.transport.seconds,
                      });
                    }}
                  >
                    ●
                  </button>
                  <span className="ae-layer-name">{layer.name || layer.text || layer.id}</span>
                  <span className="tag">
                    {layer.kind === 'text' ? '文字' : layer.kind === 'glass' ? '玻璃' : '形状'}
                  </span>
                </div>
              ))}
            </div>
          )}

          <div className="rail-section-label" style={{ marginTop: 6 }}>
            <span>代码具名节点 ({state.project.entryFile})</span>
            <span className="mono">{state.motionNodes.length}</span>
          </div>
          {state.motionNodes.length === 0 ? (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <div className="card-sub">当前工程未声明具名 TSX 节点</div>
              <button type="button" className="pill-btn" onClick={() => onOpenProject('tsx-pv')}>
                打开动效代码 PV 示例
              </button>
            </div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
              {state.motionNodes.map((n) => (
                <button
                  key={n.id}
                  type="button"
                  className={`tree-item ${!selectedAeLayerId && state.selectedMotionNodeId === n.id ? 'selected' : ''}`}
                  style={{ paddingLeft: 8 + n.depth * 12 }}
                  onClick={() => {
                    onSelectAeLayer(null);
                    onSelectMotionNode(n.id);
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, minWidth: 0 }}>
                    {n.hasOverride && <span className="scrub-dot" title="存在可视化覆盖参数" />}
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{n.label}</span>
                  </span>
                  <span className="tag">{n.kind}</span>
                </button>
              ))}
            </div>
          )}
        </div>
      </aside>
    );
  }

  // ── 3. COLOR PAGE: Clips + Look Presets + Scopes Summary ──────────────────
  if (page === 'color') {
    const gradableClips = state.timeline.clips.filter((c) => {
      const tr = state.timeline.tracks.find((t) => t.id === c.trackId);
      return tr && (tr.kind === 'video' || tr.kind === 'adjustment');
    });
    const { scopes } = state.editInspector;
    return (
      <aside className="left-rail" aria-label="调色片段与风格预设">
        <div className="rail-header">
          <span style={{ fontSize: 11, fontWeight: 500, color: 'var(--text-primary)' }}>调色片段与预设</span>
          <span className="mono card-sub">{gradableClips.length}</span>
        </div>

        <div className="rail-body">
          <div className="rail-section-label">
            <span>时间线镜头</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
            {gradableClips.map((c) => (
              <button
                key={c.id}
                type="button"
                className={`tree-item ${state.timeline.selectedClipId === c.id ? 'selected' : ''}`}
                onClick={() => onSelectClip(c.id)}
              >
                <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{c.label}</span>
                <span className="mono card-sub">{c.durationSec.toFixed(1)}s</span>
              </button>
            ))}
          </div>

          <div className="rail-section-label" style={{ marginTop: 6 }}>
            <span>电影风格预设 (Look)</span>
          </div>
          <div className="field-grid-2">
            <button type="button" className="pill-btn" style={{ justifyContent: 'center' }} onClick={() => applyLookPreset('neutral')}>
              中性还原
            </button>
            <button type="button" className="pill-btn" style={{ justifyContent: 'center' }} onClick={() => applyLookPreset('teal_orange')}>
              青橙电影
            </button>
            <button type="button" className="pill-btn" style={{ justifyContent: 'center' }} onClick={() => applyLookPreset('film_2383')}>
              2383 胶片
            </button>
            <button type="button" className="pill-btn" style={{ justifyContent: 'center' }} onClick={() => applyLookPreset('bleach')}>
              银留白
            </button>
          </div>

          <div className="rail-section-label" style={{ marginTop: 6 }}>
            <span>实时示波器读数</span>
            <span className="mono card-sub">Rec.709</span>
          </div>
          <div className="field-grid-2 mono">
            <div className="kpi-tile">
              <span className="card-sub">亮度均值</span>
              <span className="kpi-val">{Math.round(scopes.lumaMean * 100)}%</span>
            </div>
            <div className="kpi-tile">
              <span className="card-sub">肤色偏移</span>
              <span className="kpi-val">{scopes.skinDeviationDeg.toFixed(1)}°</span>
            </div>
            <div className="kpi-tile">
              <span className="card-sub">暗部裁切</span>
              <span className="kpi-val">{scopes.blackClipPct.toFixed(1)}%</span>
            </div>
            <div className="kpi-tile">
              <span className="card-sub">高光裁切</span>
              <span className="kpi-val">{scopes.whiteClipPct.toFixed(1)}%</span>
            </div>
          </div>
        </div>
      </aside>
    );
  }

  // ── 4. MUSIC PAGE: Patterns + Instrument Channels ─────────────────────────
  if (page === 'music') {
    return (
      <aside className="left-rail" aria-label="编曲段落与乐器轨道">
        <div className="rail-header">
          <span style={{ fontSize: 11, fontWeight: 500, color: 'var(--text-primary)' }}>编曲与乐器池</span>
          <span className="tag cyan mono">{state.music.bpm} BPM</span>
        </div>

        <div className="rail-body">
          <div className="field-row" style={{ padding: '4px 6px', background: 'var(--bg-input)', borderRadius: 3 }}>
            <span className="card-sub">调性锁</span>
            <span className="tag violet">{state.music.scaleLock}</span>
          </div>

          <div className="rail-section-label">
            <span>乐句段落 (Pattern)</span>
            <span className="mono">{state.music.patterns.length}</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
            {state.music.patterns.map((p) => (
              <button
                key={p.id}
                type="button"
                className={`tree-item ${state.music.activePatternId === p.id ? 'selected' : ''}`}
                onClick={() => onSelectMusicPattern(p.id)}
              >
                <span>{p.name}</span>
                <span className="mono card-sub">{p.bars} 小节</span>
              </button>
            ))}
          </div>

          <div className="rail-section-label" style={{ marginTop: 6 }}>
            <span>合成器与音源通道</span>
            <span className="mono">{state.music.channels.length}</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
            {state.music.channels.map((ch) => (
              <button
                key={ch.id}
                type="button"
                className={`tree-item ${state.music.selectedChannelId === ch.id ? 'selected' : ''}`}
                onClick={() => onSelectMusicChannel(ch.id)}
              >
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
                  <span style={{ width: 7, height: 7, borderRadius: 2, background: ch.color, flexShrink: 0 }} />
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{ch.name}</span>
                </span>
                <span className="tag">{ch.engine.toUpperCase()}</span>
              </button>
            ))}
          </div>
        </div>
      </aside>
    );
  }

  // ── 5. OVERVIEW PAGE: Final Master Sections & Composition Breakdown ───────
  if (page === 'overview') {
    const videoClips = state.timeline.clips.filter((c) => {
      const tr = state.timeline.tracks.find((t) => t.id === c.trackId);
      return tr?.kind === 'video';
    });
    const subClips = state.timeline.clips.filter((c) => {
      const tr = state.timeline.tracks.find((t) => t.id === c.trackId);
      return tr?.kind === 'subtitle';
    });
    const audioClips = state.timeline.clips.filter((c) => {
      const tr = state.timeline.tracks.find((t) => t.id === c.trackId);
      return tr?.kind === 'audio';
    });
    const enabledAeCount = aeLayers.filter((l) => l.enabled).length;
    const pfx = state.editInspector.postFx;
    const activePostFxCount = pfx
      ? [
          pfx.bloomIntensity > 0,
          pfx.chromaticAberrationPx > 0,
          pfx.vignette > 0,
          pfx.scanlines > 0,
          pfx.filmGrain > 0,
          pfx.halationStrength > 0,
          pfx.radialBlurStrength > 0,
        ].filter(Boolean).length
      : 0;

    return (
      <aside className="left-rail" aria-label="最终成片结构与分幕">
        <div className="rail-header">
          <span style={{ fontSize: 11, fontWeight: 500, color: 'var(--text-primary)' }}>成片结构总览</span>
          <span className="tag cyan mono">{state.project.durationSec}s</span>
        </div>

        <div className="rail-body">
          <div className="field-grid-2 mono">
            <div className="kpi-tile">
              <span className="card-sub">输出画幅</span>
              <span className="kpi-val">{state.project.width}×{state.project.height}</span>
            </div>
            <div className="kpi-tile">
              <span className="card-sub">帧率 / 总帧</span>
              <span className="kpi-val">{state.project.fps}p · {state.transport.totalFrames}</span>
            </div>
          </div>

          <div className="rail-section-label">
            <span>章节与分幕快跳</span>
            <span className="mono">{state.timeline.markers.length}</span>
          </div>
          {state.timeline.markers.length === 0 ? (
            <div className="card-sub">当前工程未设章节标记，可直接在下方故事板点击任意镜头跳转。</div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
              {state.timeline.markers.map((m) => {
                const targetFrame = Math.round(m.timeSec * state.transport.fps);
                return (
                  <button
                    key={m.id}
                    type="button"
                    className="tree-item"
                    onClick={() => onSeekFrame(targetFrame)}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
                      <span style={{ width: 7, height: 7, borderRadius: 2, background: m.color, flexShrink: 0 }} />
                      <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{m.label}</span>
                    </span>
                    <span className="mono card-sub">{m.timeSec.toFixed(1)}s</span>
                  </button>
                );
              })}
            </div>
          )}

          <div className="rail-section-label" style={{ marginTop: 4 }}>
            <span>最终导出包含内容</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
            <div className="ov-comp-row">
              <div className="ov-comp-meta">
                <span style={{ color: 'var(--text-primary)' }}>视频与字幕轨道</span>
                <span className="card-sub">{videoClips.length} 段视频 · {subClips.length} 条字幕</span>
              </div>
              <button type="button" className="resolve-tl-tool" onClick={() => onJumpPage('edit')}>
                剪辑 →
              </button>
            </div>

            <div className="ov-comp-row">
              <div className="ov-comp-meta">
                <span style={{ color: 'var(--text-primary)' }}>动效图层与后期</span>
                <span className="card-sub">{enabledAeCount} AE 层 · {state.motionNodes.length} 代码节点 · {activePostFxCount} PostFX</span>
              </div>
              <button type="button" className="resolve-tl-tool" onClick={() => onJumpPage('motion')}>
                动效 →
              </button>
            </div>

            <div className="ov-comp-row">
              <div className="ov-comp-meta">
                <span style={{ color: 'var(--text-primary)' }}>调色与风格化</span>
                <span className="card-sub">对比 {state.editInspector.grade.contrast.toFixed(2)} · 饱和 {state.editInspector.grade.saturation.toFixed(2)}</span>
              </div>
              <button type="button" className="resolve-tl-tool" onClick={() => onJumpPage('color')}>
                调色 →
              </button>
            </div>

            <div className="ov-comp-row">
              <div className="ov-comp-meta">
                <span style={{ color: 'var(--text-primary)' }}>音频与编曲母带</span>
                <span className="card-sub">{audioClips.length} 主轨 · {state.music.bpm} BPM · {state.music.masterLufs.toFixed(1)} LUFS</span>
              </div>
              <button type="button" className="resolve-tl-tool" onClick={() => onJumpPage('music')}>
                音频 →
              </button>
            </div>

            <div className="ov-comp-row">
              <div className="ov-comp-meta">
                <span style={{ color: 'var(--text-primary)' }}>3D 场景与绑定</span>
                <span className="card-sub">{state.forge3d.triangleCount.toLocaleString()} 面 · {state.forge3d.animations.length} 动作</span>
              </div>
              <button type="button" className="resolve-tl-tool" onClick={() => onJumpPage('forge3d')}>
                3D →
              </button>
            </div>
          </div>
        </div>
      </aside>
    );
  }

  // ── 6. 3D FORGE PAGE: Parametric / SDF Tree + Skeleton & Animations ───────
  return (
    <aside className="left-rail" aria-label="3D 场景大纲与骨骼">
      <div className="rail-header">
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 11, fontWeight: 500, color: 'var(--text-primary)' }}>
          <CubeIcon size={12} />
          <span>3D 建模大纲</span>
        </span>
        <span className="mono card-sub">{state.forge3d.triangleCount.toLocaleString()} 面</span>
      </div>

      <div className="rail-body">
        <div className="rail-section-label">
          <span>参数化 / SDF 节点树</span>
          <span className="mono">{state.forge3d.nodes.length}</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
          {state.forge3d.nodes.map((node) => (
            <button
              key={node.id}
              type="button"
              className={`tree-item ${state.forge3d.selectedNodeId === node.id ? 'selected' : ''}`}
              style={{ paddingLeft: 8 + node.depth * 12 }}
              onClick={() => onSelectForgeNode(node.id)}
            >
              <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{node.name}</span>
              <span className="tag violet">{node.opKind}</span>
            </button>
          ))}
        </div>

        <div className="rail-section-label" style={{ marginTop: 6 }}>
          <span>骨骼与 IK 绑定</span>
          <span className="mono">{state.forge3d.skeletonJoints.length}</span>
        </div>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
          {state.forge3d.skeletonJoints.map((j) => (
            <span key={j.id} className={`tag ${j.ikTarget ? 'cyan' : ''}`}>
              {j.name}
            </span>
          ))}
        </div>

        <div className="rail-section-label" style={{ marginTop: 6 }}>
          <span>动作片段</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
          {state.forge3d.animations.map((a) => (
            <button
              key={a.id}
              type="button"
              className={`tree-item ${state.forge3d.activeAnimationId === a.id ? 'selected' : ''}`}
              onClick={() => onSelectForgeAnim(a.id)}
            >
              <span>{a.name}</span>
              <span className="mono card-sub">{a.durationSec}s</span>
            </button>
          ))}
        </div>
      </div>
    </aside>
  );
};
