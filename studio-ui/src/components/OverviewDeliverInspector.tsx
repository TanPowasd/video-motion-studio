import React, { useState } from 'react';
import type {
  ExportJobConfig,
  ExportProgressEvent,
  ExportTarget,
  StudioState,
} from '../ipc/types';
import { CollapsibleCard } from './CollapsibleCard';
import { DiffIcon, ExportIcon } from './Icons';

interface OverviewDeliverInspectorProps {
  state: StudioState;
  exportProgress: ExportProgressEvent | null;
  onStartExport: (cfg: ExportJobConfig) => void;
  onRunAudit: () => void;
  onOpenCopilot: () => void;
  onOpenWriteback: () => void;
}

const TARGETS: Array<{ id: ExportTarget; label: string }> = [
  { id: 'mp4', label: 'MP4' },
  { id: 'glb', label: '3D GLB' },
  { id: 'music', label: '音频' },
  { id: 'nle', label: '非编' },
];

export const OverviewDeliverInspector: React.FC<OverviewDeliverInspectorProps> = ({
  state,
  exportProgress,
  onStartExport,
  onRunAudit,
  onOpenCopilot,
  onOpenWriteback,
}) => {
  const [target, setTarget] = useState<ExportTarget>('mp4');
  const [codec, setCodec] = useState<'h264_hw' | 'hevc_hw' | 'av1_hw' | 'libx264'>('h264_hw');
  const [resolution, setResolution] = useState<'1080p' | '4k' | '720p'>('1080p');
  const [speedPreset, setSpeedPreset] = useState<'fast' | 'balanced' | 'quality'>('balanced');
  const [rangeMode, setRangeMode] = useState<'full' | 'inout'>('full');
  const [nleFormat, setNleFormat] = useState<'fcpxml' | 'otio'>('fcpxml');
  const [includeBlenderPy, setIncludeBlenderPy] = useState(true);
  const [includeMidi, setIncludeMidi] = useState(true);
  const [includeStems, setIncludeStems] = useState(true);

  const pendingInbox = state.inbox.filter((r) => r.status !== 'done').length;
  const hasHotErr = Boolean(state.diagnostics.hotReloadError);
  const detOk = state.diagnostics.lastDeterminismDiff === 0;
  const peakOk = state.music.masterPeakDb <= -1.0;
  const isRunning = exportProgress?.status === 'running';

  const outputPath = (() => {
    const base = state.project.name || 'output';
    if (target === 'mp4') return `out/${base}.mp4`;
    if (target === 'glb') return `out/${base}.glb`;
    if (target === 'music') return `out/${base}_master.wav`;
    return `out/${base}.${nleFormat}`;
  })();

  const triggerExport = () => {
    const dims =
      resolution === '4k'
        ? { width: 3840, height: 2160 }
        : resolution === '720p'
          ? { width: 1280, height: 720 }
          : { width: 1920, height: 1080 };
    onStartExport({
      target,
      outputPath,
      codec,
      speedPreset,
      width: dims.width,
      height: dims.height,
      fps: state.project.fps,
      rangeMode,
      normalizeLufs: -14,
      includeBlenderPy,
      includeAnimations: true,
      includeMidi,
      includeStems,
      nleFormat,
    });
  };

  return (
    <>
      {/* 1. Final Output Readiness & Preflight Checklist */}
      <CollapsibleCard
        title="成片交付预检"
        right={
          <button
            type="button"
            className="resolve-tl-tool"
            onClick={(e) => {
              e.stopPropagation();
              onRunAudit();
            }}
          >
            刷新体检
          </button>
        }
      >
        <div className="ov-check-list">
          <div className="field-row">
            <span className="field-label">脚本与工程编译</span>
            <span className={`tag ${hasHotErr ? 'crimson' : 'green'}`}>
              {hasHotErr ? '存在报错' : '零错误'}
            </span>
          </div>

          <div className="field-row">
            <span className="field-label">位级确定性校验</span>
            <span className={`tag ${detOk ? 'green' : 'amber'}`}>
              {detOk ? 'max_diff = 0' : '待体检'}
            </span>
          </div>

          <div className="field-row">
            <span className="field-label">母带响度与峰值</span>
            <span className={`tag ${peakOk ? 'green' : 'amber'} mono`}>
              {state.music.masterLufs.toFixed(1)} LUFS / {state.music.masterPeakDb.toFixed(1)} dB
            </span>
          </div>

          <div className="field-row">
            <span className="field-label">待处理 AI 批注</span>
            {pendingInbox > 0 ? (
              <button type="button" className="tag amber" onClick={onOpenCopilot} title="查看未完成批注">
                {pendingInbox} 条未处理 →
              </button>
            ) : (
              <span className="tag green">已全部清零</span>
            )}
          </div>

          <div className="field-row">
            <span className="field-label">可视化微调 Overrides</span>
            {state.overrides.length > 0 ? (
              <button type="button" className="tag cyan" onClick={onOpenWriteback} title="导出将自动应用微调，也可写回源码">
                <DiffIcon size={9} /> {state.overrides.length} 处（可写回）
              </button>
            ) : (
              <span className="tag green">已与源码一致</span>
            )}
          </div>
        </div>
      </CollapsibleCard>

      {/* 2. Inline Final Export Control */}
      <CollapsibleCard title="成片导出与交付">
        <div className="workspace-segment" style={{ width: '100%' }}>
          {TARGETS.map((t) => (
            <button
              key={t.id}
              type="button"
              className={`ws-pill ${target === t.id ? 'active' : ''}`}
              style={{ flex: 1, padding: '0 4px' }}
              onClick={() => setTarget(t.id)}
            >
              {t.label}
            </button>
          ))}
        </div>

        {target === 'mp4' && (
          <div className="field-grid-2">
            <div style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
              <span className="card-sub">分辨率</span>
              <select className="select-input" value={resolution} onChange={(e) => setResolution(e.target.value as typeof resolution)}>
                <option value="1080p">1080p HD</option>
                <option value="4k">4K UHD</option>
                <option value="720p">720p 代理</option>
              </select>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
              <span className="card-sub">编码器</span>
              <select className="select-input" value={codec} onChange={(e) => setCodec(e.target.value as typeof codec)}>
                <option value="h264_hw">H.264 硬件</option>
                <option value="hevc_hw">HEVC 硬件</option>
                <option value="av1_hw">AV1 硬件</option>
                <option value="libx264">x264 CPU</option>
              </select>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
              <span className="card-sub">质量档位</span>
              <select className="select-input" value={speedPreset} onChange={(e) => setSpeedPreset(e.target.value as typeof speedPreset)}>
                <option value="fast">极速预览</option>
                <option value="balanced">均衡交付</option>
                <option value="quality">高码率母带</option>
              </select>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
              <span className="card-sub">导出区间</span>
              <select className="select-input" value={rangeMode} onChange={(e) => setRangeMode(e.target.value as typeof rangeMode)}>
                <option value="full">完整 ({state.project.durationSec}s)</option>
                <option value="inout">入出点选区</option>
              </select>
            </div>
          </div>
        )}

        {target === 'glb' && (
          <label className="field-row" style={{ cursor: 'pointer' }}>
            <span className="card-sub">附带 Blender 一键脚本 (.py)</span>
            <input type="checkbox" checked={includeBlenderPy} onChange={(e) => setIncludeBlenderPy(e.target.checked)} />
          </label>
        )}

        {target === 'music' && (
          <>
            <label className="field-row" style={{ cursor: 'pointer' }}>
              <span className="card-sub">导出标准多轨 MIDI (.mid)</span>
              <input type="checkbox" checked={includeMidi} onChange={(e) => setIncludeMidi(e.target.checked)} />
            </label>
            <label className="field-row" style={{ cursor: 'pointer' }}>
              <span className="card-sub">导出分轨 Stems + 母带 WAV</span>
              <input type="checkbox" checked={includeStems} onChange={(e) => setIncludeStems(e.target.checked)} />
            </label>
          </>
        )}

        {target === 'nle' && (
          <select className="select-input" value={nleFormat} onChange={(e) => setNleFormat(e.target.value as 'fcpxml' | 'otio')}>
            <option value="fcpxml">FCPXML v1.10 (Resolve / PR / FCP)</option>
            <option value="otio">OpenTimelineIO (.otio)</option>
          </select>
        )}

        <div className="mono card-sub" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
          输出：{outputPath}
        </div>

        <button
          type="button"
          className="pill-btn primary"
          style={{ width: '100%', height: 28, justifyContent: 'center' }}
          disabled={isRunning || hasHotErr}
          onClick={triggerExport}
        >
          <ExportIcon size={12} />
          <span>{isRunning ? '正在渲染最终成片…' : '开始导出最终成片'}</span>
        </button>

        {exportProgress && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 5, paddingTop: 4 }}>
            <div className="field-row">
              <span className="card-sub" style={{ color: 'var(--text-primary)' }}>{exportProgress.message}</span>
              <span className="mono card-sub">{Math.round(exportProgress.progress * 100)}%</span>
            </div>
            <div style={{ width: '100%', height: 5, background: 'var(--bg-input)', borderRadius: 99, overflow: 'hidden' }}>
              <div
                style={{
                  width: `${Math.round(exportProgress.progress * 100)}%`,
                  height: '100%',
                  background: exportProgress.status === 'done' ? 'var(--accent-teal)' : 'var(--accent-blue)',
                  transition: 'width 160ms linear',
                }}
              />
            </div>
            {exportProgress.encoderUsed && (
              <span className="mono card-sub">{exportProgress.encoderUsed}</span>
            )}
          </div>
        )}
      </CollapsibleCard>
    </>
  );
};
