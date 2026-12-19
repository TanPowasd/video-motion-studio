import React, { useEffect, useMemo, useRef, useState } from 'react';
import { ipcBridge } from '../ipc/bridge';
import type {
  ExportJobConfig,
  ExportProgressEvent,
  ExportTarget,
  StudioState,
} from '../ipc/types';
import { CollapsibleCard } from './CollapsibleCard';
import { DiffIcon, ExportIcon } from './Icons';
import { computeContainFrameRect } from './MockViewportCanvas';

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

const SnapshotIcon: React.FC<{ size?: number }> = ({ size = 12 }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.45"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d="M2.2 5.4A1.2 1.2 0 0 1 3.4 4.2h1.7L6.2 2.8h3.6l1.1 1.4h1.7a1.2 1.2 0 0 1 1.2 1.2v6.4A1.2 1.2 0 0 1 12.6 13H3.4a1.2 1.2 0 0 1-1.2-1.2z" />
    <circle cx="8" cy="8.5" r="2.4" />
  </svg>
);

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 KB';
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  const mb = bytes / (1024 * 1024);
  if (mb >= 1024) return `${(mb / 1024).toFixed(2)} GB`;
  return `${mb >= 100 ? mb.toFixed(0) : mb.toFixed(1)} MB`;
}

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

  const [capturing, setCapturing] = useState(false);
  const [snapshotStatus, setSnapshotStatus] = useState<{ ok: boolean; text: string } | null>(null);
  const feedbackTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (feedbackTimerRef.current !== null) {
        window.clearTimeout(feedbackTimerRef.current);
      }
    };
  }, []);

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

  const activeDurationSec = useMemo(() => {
    if (rangeMode === 'inout') {
      const span = state.timeline.outSec - state.timeline.inSec;
      if (span > 0.05) return span;
    }
    return Math.max(0.5, state.project.durationSec || state.transport.totalFrames / Math.max(1, state.project.fps));
  }, [rangeMode, state.timeline.inSec, state.timeline.outSec, state.project.durationSec, state.transport.totalFrames, state.project.fps]);

  // Dynamic output bitrate & file size estimation
  const deliveryEstimate = useMemo(() => {
    const fps = Math.max(1, state.project.fps);
    const frameCount = Math.max(1, Math.round(activeDurationSec * fps));

    if (target === 'mp4') {
      const resFactor = resolution === '4k' ? 3.4 : resolution === '720p' ? 0.45 : 1.0;
      const fpsFactor = fps <= 24 ? 0.88 : fps <= 30 ? 1.0 : fps <= 50 ? 1.28 : 1.48;
      const presetFactor = speedPreset === 'fast' ? 0.65 : speedPreset === 'quality' ? 1.75 : 1.0;
      const codecFactor =
        codec === 'av1_hw' ? 0.58 : codec === 'hevc_hw' ? 0.72 : codec === 'libx264' ? 0.92 : 1.0;
      const videoMbps = 12.0 * resFactor * fpsFactor * presetFactor * codecFactor;
      const audioMbps = speedPreset === 'quality' ? 0.32 : 0.192;
      const totalMbps = videoMbps + audioMbps;
      const estBytes = ((totalMbps * 1_000_000) / 8) * activeDurationSec;
      return {
        rateLabel: '预计码率',
        rateText: `${totalMbps.toFixed(1)} Mbps`,
        sizeLabel: '预计文件大小',
        sizeText: `≈ ${formatBytes(estBytes)}`,
        subNote: `${activeDurationSec.toFixed(1)}s · ${frameCount.toLocaleString()} 帧`,
      };
    }

    if (target === 'music') {
      const wavMbps = 2.304; // 48kHz 24-bit stereo PCM
      const trackMult = 1 + (includeStems ? Math.max(1, state.music.channels.length) : 0);
      const estBytes = ((wavMbps * 1_000_000) / 8) * activeDurationSec * trackMult + (includeMidi ? 24_000 : 0);
      return {
        rateLabel: '预计码率',
        rateText: `${wavMbps.toFixed(1)} Mbps PCM`,
        sizeLabel: '预计文件大小',
        sizeText: `≈ ${formatBytes(estBytes)}`,
        subNote: includeStems ? `母带 + ${state.music.channels.length} 分轨` : '立体声母带 24-bit',
      };
    }

    if (target === 'glb') {
      const meshBytes =
        Math.max(140_000, state.forge3d.vertexCount * 56 + state.forge3d.triangleCount * 14) +
        (includeBlenderPy ? 6_400 : 0);
      return {
        rateLabel: '网格体量',
        rateText: `${(state.forge3d.triangleCount / 1000).toFixed(1)}k 面`,
        sizeLabel: '预计文件大小',
        sizeText: `≈ ${formatBytes(meshBytes)}`,
        subNote: includeBlenderPy ? 'GLB + Blender .py' : '标准 PBR GLB',
      };
    }

    const nleBytes = 36_000 + state.timeline.clips.length * 2_400 + state.timeline.markers.length * 420;
    return {
      rateLabel: '工程格式',
      rateText: nleFormat === 'fcpxml' ? 'FCPXML 1.10' : 'OTIO JSON',
      sizeLabel: '预计文件大小',
      sizeText: `≈ ${formatBytes(nleBytes)}`,
      subNote: `${state.timeline.tracks.length} 轨 · ${state.timeline.clips.length} 片段`,
    };
  }, [
    target,
    resolution,
    codec,
    speedPreset,
    activeDurationSec,
    state.project.fps,
    includeStems,
    includeMidi,
    includeBlenderPy,
    nleFormat,
    state.music.channels.length,
    state.forge3d.vertexCount,
    state.forge3d.triangleCount,
    state.timeline.clips.length,
    state.timeline.markers.length,
    state.timeline.tracks.length,
  ]);

  const showFeedback = (ok: boolean, text: string) => {
    setSnapshotStatus({ ok, text });
    if (feedbackTimerRef.current !== null) {
      window.clearTimeout(feedbackTimerRef.current);
    }
    feedbackTimerRef.current = window.setTimeout(() => {
      setSnapshotStatus(null);
      feedbackTimerRef.current = null;
    }, 4200);
  };

  const handleCaptureSnapshot = async () => {
    if (capturing) return;
    setCapturing(true);
    const frame = state.transport.frame;
    const frameTag = `f${String(frame).padStart(4, '0')}`;
    const safeProject = (state.project.name || 'vmotion').replace(/[^a-zA-Z0-9_-]/g, '_');

    try {
      if (ipcBridge.isNativeHost) {
        // Native wry host exposes `save_snapshot` IPC command
        const callRaw = ipcBridge.call.bind(ipcBridge) as unknown as (
          method: string,
          params: Record<string, unknown>,
        ) => Promise<{ outputPath?: string; output_path?: string }>;
        const res = await callRaw('save_snapshot', { frame });
        const saved = res?.outputPath || res?.output_path || `out/snapshot-${frameTag}.png`;
        showFeedback(true, `已保存：${saved}`);
      } else {
        const srcCanvas = document.querySelector<HTMLCanvasElement>(
          '#viewport-slot canvas.mock-stage-canvas, #viewport-slot canvas.vp-native-canvas',
        );
        if (!srcCanvas || srcCanvas.width === 0 || srcCanvas.height === 0) {
          throw new Error('当前未检测到可截取的预览画布');
        }

        // Crop cleanly to the contained project frame rect (eliminating letterbox stage well)
        const cssW = Math.max(1, srcCanvas.clientWidth || srcCanvas.width);
        const cssH = Math.max(1, srcCanvas.clientHeight || srcCanvas.height);
        const scaleX = srcCanvas.width / cssW;
        const scaleY = srcCanvas.height / cssH;
        const rect = computeContainFrameRect(cssW, cssH, state.project.width, state.project.height);
        const sx = Math.max(0, Math.round(rect.fx * scaleX));
        const sy = Math.max(0, Math.round(rect.fy * scaleY));
        const sw = Math.min(srcCanvas.width - sx, Math.max(2, Math.round(rect.fw * scaleX)));
        const sh = Math.min(srcCanvas.height - sy, Math.max(2, Math.round(rect.fh * scaleY)));

        const outCanvas = document.createElement('canvas');
        outCanvas.width = sw;
        outCanvas.height = sh;
        const outCtx = outCanvas.getContext('2d');
        if (!outCtx) throw new Error('无法初始化 PNG 导出上下文');
        outCtx.drawImage(srcCanvas, sx, sy, sw, sh, 0, 0, sw, sh);

        const dataUrl = outCanvas.toDataURL('image/png');
        const filename = `${safeProject}_${frameTag}.png`;
        const link = document.createElement('a');
        link.href = dataUrl;
        link.download = filename;
        document.body.appendChild(link);
        link.click();
        link.remove();
        showFeedback(true, `已截取：${filename}`);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : '截帧失败';
      showFeedback(false, msg);
    } finally {
      setCapturing(false);
    }
  };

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
    <div className="ov-deliver-compact">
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
            <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
              <span className="card-sub">分辨率</span>
              <select className="select-input" value={resolution} onChange={(e) => setResolution(e.target.value as typeof resolution)}>
                <option value="1080p">1080p HD</option>
                <option value="4k">4K UHD</option>
                <option value="720p">720p 代理</option>
              </select>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
              <span className="card-sub">编码器</span>
              <select className="select-input" value={codec} onChange={(e) => setCodec(e.target.value as typeof codec)}>
                <option value="h264_hw">H.264 硬件</option>
                <option value="hevc_hw">HEVC 硬件</option>
                <option value="av1_hw">AV1 硬件</option>
                <option value="libx264">x264 CPU</option>
              </select>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
              <span className="card-sub">质量档位</span>
              <select className="select-input" value={speedPreset} onChange={(e) => setSpeedPreset(e.target.value as typeof speedPreset)}>
                <option value="fast">极速预览</option>
                <option value="balanced">均衡交付</option>
                <option value="quality">高码率母带</option>
              </select>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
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

        {/* Dynamic Bitrate & File Size Telemetry Strip */}
        <div className="ov-est-strip" aria-label="预计码率与文件大小">
          <div className="ov-est-tile">
            <span className="ov-est-label">{deliveryEstimate.rateLabel}</span>
            <span className="ov-est-value mono">{deliveryEstimate.rateText}</span>
          </div>
          <div className="ov-est-tile">
            <span className="ov-est-label">{deliveryEstimate.sizeLabel}</span>
            <span className="ov-est-value mono">{deliveryEstimate.sizeText}</span>
          </div>
        </div>

        <div className="ov-est-meta mono">
          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }} title={outputPath}>
            输出：{outputPath}
          </span>
          <span style={{ flexShrink: 0 }}>{deliveryEstimate.subNote}</span>
        </div>

        <div className="ov-deliver-actions">
          <button
            type="button"
            className="pill-btn primary ov-export-btn"
            disabled={isRunning || hasHotErr}
            onClick={triggerExport}
          >
            <ExportIcon size={12} />
            <span>{isRunning ? '渲染中…' : '开始导出成片'}</span>
          </button>
          <button
            type="button"
            className="pill-btn ov-snapshot-btn"
            disabled={capturing}
            onClick={() => void handleCaptureSnapshot()}
            title={`截取当前帧 #${state.transport.frame} 为无损 PNG 图片`}
          >
            <SnapshotIcon size={12} />
            <span>{capturing ? '截帧中…' : '截取当前帧 PNG'}</span>
          </button>
        </div>

        {snapshotStatus && (
          <div className={`ov-snapshot-feedback mono ${snapshotStatus.ok ? '' : 'error'}`} role="status">
            <span className="ov-snapshot-path" title={snapshotStatus.text}>
              {snapshotStatus.ok ? '✓ ' : '✕ '}
              {snapshotStatus.text}
            </span>
          </div>
        )}

        {exportProgress && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 4, paddingTop: 2 }}>
            <div className="field-row">
              <span className="card-sub" style={{ color: 'var(--text-primary)' }}>{exportProgress.message}</span>
              <span className="mono card-sub">{Math.round(exportProgress.progress * 100)}%</span>
            </div>
            <div style={{ width: '100%', height: 4, background: 'var(--bg-input)', borderRadius: 99, overflow: 'hidden' }}>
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
    </div>
  );
};
