import React, { useState } from 'react';
import type { ExportJobConfig, ExportProgressEvent, ExportTarget, ProjectMeta } from '../ipc/types';
import { CloseIcon, ExportIcon } from './Icons';

interface ExportModalProps {
  open: boolean;
  initialTarget: ExportTarget;
  project: ProjectMeta;
  progress: ExportProgressEvent | null;
  onClose: () => void;
  onStartExport: (config: ExportJobConfig) => void;
}

const TARGETS: Array<{ id: ExportTarget; label: string }> = [
  { id: 'mp4', label: 'MP4 Video 视频' },
  { id: 'glb', label: '3D .glb + Blender .py' },
  { id: 'music', label: 'Music .mid + Stems' },
  { id: 'nle', label: 'NLE .fcpxml / .otio' },
];

export const ExportModal: React.FC<ExportModalProps> = ({
  open,
  initialTarget,
  project,
  progress,
  onClose,
  onStartExport,
}) => {
  const [target, setTarget] = useState<ExportTarget>(initialTarget);
  const [codec, setCodec] = useState<'h264_hw' | 'hevc_hw' | 'av1_hw' | 'libx264'>('h264_hw');
  const [speedPreset, setSpeedPreset] = useState<'fast' | 'balanced' | 'quality'>('balanced');
  const [resolution, setResolution] = useState<'1080p' | '4k' | '720p'>('1080p');
  const [rangeMode, setRangeMode] = useState<'full' | 'inout'>('full');
  const [includeBlenderPy, setIncludeBlenderPy] = useState(true);
  const [includeAnimations, setIncludeAnimations] = useState(true);
  const [includeMidi, setIncludeMidi] = useState(true);
  const [includeStems, setIncludeStems] = useState(true);
  const [nleFormat, setNleFormat] = useState<'fcpxml' | 'otio'>('fcpxml');

  React.useEffect(() => {
    if (open) setTarget(initialTarget);
  }, [open, initialTarget]);

  if (!open) return null;

  const defaultPath = () => {
    const base = project.name || 'output';
    if (target === 'mp4') return `out/${base}.mp4`;
    if (target === 'glb') return `out/${base}.glb`;
    if (target === 'music') return `out/${base}_master.wav`;
    return `out/${base}.${nleFormat}`;
  };

  const handleSubmit = () => {
    const dims =
      resolution === '4k' ? { width: 3840, height: 2160 } : resolution === '720p' ? { width: 1280, height: 720 } : { width: 1920, height: 1080 };
    onStartExport({
      target,
      outputPath: defaultPath(),
      codec,
      speedPreset,
      width: dims.width,
      height: dims.height,
      fps: project.fps,
      rangeMode,
      normalizeLufs: -14,
      includeBlenderPy,
      includeAnimations,
      includeMidi,
      includeStems,
      nleFormat,
    });
  };

  const isRunning = progress?.status === 'running';

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" style={{ width: 'min(620px, 100%)' }} onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true">
        <div className="modal-header">
          <div className="modal-title">
            <ExportIcon size={15} />
            <span>Export & Interchange 导出与生态互通</span>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close">
            <CloseIcon size={14} />
          </button>
        </div>

        <div className="modal-body">
          <div className="workspace-segment" style={{ width: '100%' }}>
            {TARGETS.map((t) => (
              <button
                key={t.id}
                type="button"
                className={`ws-pill ${target === t.id ? 'active' : ''}`}
                style={{ flex: 1, justifyContent: 'center' }}
                onClick={() => setTarget(t.id)}
              >
                {t.label}
              </button>
            ))}
          </div>

          {target === 'mp4' && (
            <div className="card">
              <div className="card-title">
                <span>GPU Zero-Alloc NV12 Hardware Encoder 硬件渲染导出</span>
                <span className="tag green">-14 LUFS AAC</span>
              </div>
              <div className="field-grid-2">
                <div>
                  <div className="card-sub">Codec 编码器 (Auto HW Probe)</div>
                  <select className="select-input" value={codec} onChange={(e) => setCodec(e.target.value as typeof codec)}>
                    <option value="h264_hw">H.264 (NVENC / QSV / AMF)</option>
                    <option value="hevc_hw">HEVC H.265 (Hardware)</option>
                    <option value="av1_hw">AV1 (Hardware)</option>
                    <option value="libx264">x264 (Deterministic CPU Fallback)</option>
                  </select>
                </div>
                <div>
                  <div className="card-sub">Speed / Quality 档位</div>
                  <select className="select-input" value={speedPreset} onChange={(e) => setSpeedPreset(e.target.value as typeof speedPreset)}>
                    <option value="fast">Fast 极速预览</option>
                    <option value="balanced">Balanced 均衡交付</option>
                    <option value="quality">Quality 高码率母带</option>
                  </select>
                </div>
                <div>
                  <div className="card-sub">Resolution 分辨率</div>
                  <select className="select-input" value={resolution} onChange={(e) => setResolution(e.target.value as typeof resolution)}>
                    <option value="1080p">1920 × 1080 (Full HD)</option>
                    <option value="4k">3840 × 2160 (4K UHD)</option>
                    <option value="720p">1280 × 720 (Proxy)</option>
                  </select>
                </div>
                <div>
                  <div className="card-sub">Range 导出区间</div>
                  <select className="select-input" value={rangeMode} onChange={(e) => setRangeMode(e.target.value as typeof rangeMode)}>
                    <option value="full">Full Timeline 完整时长 ({project.durationSec}s)</option>
                    <option value="inout">Work Area In-Out 选区</option>
                  </select>
                </div>
              </div>
            </div>
          )}

          {target === 'glb' && (
            <div className="card">
              <div className="card-title">
                <span>Lossless glTF 2.0 Binary (.glb) → Blender</span>
                <span className="tag violet">Skinned + PBR + Morph</span>
              </div>
              <label className="field-row" style={{ cursor: 'pointer' }}>
                <span>Include Skeleton Skinning & Keyframe Animations 包含骨骼蒙皮与动画</span>
                <input type="checkbox" checked={includeAnimations} onChange={(e) => setIncludeAnimations(e.target.checked)} />
              </label>
              <label className="field-row" style={{ cursor: 'pointer' }}>
                <span>Generate one-click import_to_blender.py (Cycles/Eevee Rig) 生成一键导入脚本</span>
                <input type="checkbox" checked={includeBlenderPy} onChange={(e) => setIncludeBlenderPy(e.target.checked)} />
              </label>
            </div>
          )}

          {target === 'music' && (
            <div className="card">
              <div className="card-title">
                <span>AI FL Studio Audio & MIDI Interchange</span>
                <span className="tag cyan">48kHz Deterministic</span>
              </div>
              <label className="field-row" style={{ cursor: 'pointer' }}>
                <span>Export Standard MIDI File (.mid) 导出标准多轨 MIDI</span>
                <input type="checkbox" checked={includeMidi} onChange={(e) => setIncludeMidi(e.target.checked)} />
              </label>
              <label className="field-row" style={{ cursor: 'pointer' }}>
                <span>Export Per-Channel Stems WAV + Master (-14 LUFS) 导出分轨与母带</span>
                <input type="checkbox" checked={includeStems} onChange={(e) => setIncludeStems(e.target.checked)} />
              </label>
            </div>
          )}

          {target === 'nle' && (
            <div className="card">
              <div className="card-title">
                <span>NLE Sequence Interchange (Premiere Pro / DaVinci Resolve)</span>
              </div>
              <select className="select-input" value={nleFormat} onChange={(e) => setNleFormat(e.target.value as 'fcpxml' | 'otio')}>
                <option value="fcpxml">FCPXML v1.10 (.fcpxml) — Resolve / FCP / PR</option>
                <option value="otio">OpenTimelineIO (.otio) — Universal Studio Pipeline</option>
              </select>
              <div className="card-sub">Preserves tracks, J/L cuts, markers, speed ramps, and source timecodes.</div>
            </div>
          )}

          <div className="field-row mono card-sub">
            <span>Output Path: {defaultPath()}</span>
          </div>

          {progress && (
            <div className="card" style={{ borderColor: progress.status === 'done' ? 'var(--accent-green)' : 'var(--accent-cyan)' }}>
              <div className="card-title">
                <span>{progress.message}</span>
                <div style={{ display: 'flex', gap: 6 }}>
                  {progress.encoderUsed && <span className="tag cyan mono">{progress.encoderUsed}</span>}
                  {progress.determinismMaxDiff !== undefined && (
                    <span className={`tag ${progress.determinismMaxDiff === 0 ? 'green' : 'crimson'} mono`}>
                      determinism_max_diff = {progress.determinismMaxDiff}
                    </span>
                  )}
                </div>
              </div>
              <div style={{ width: '100%', height: 7, background: 'var(--bg-input)', borderRadius: 99, overflow: 'hidden' }}>
                <div
                  style={{
                    width: `${Math.round(progress.progress * 100)}%`,
                    height: '100%',
                    background: progress.status === 'done' ? 'var(--accent-green)' : 'var(--accent-cyan)',
                    transition: 'width 160ms linear',
                  }}
                />
              </div>
            </div>
          )}
        </div>

        <div className="modal-footer">
          <button type="button" className="pill-btn" onClick={onClose}>
            Close 关闭
          </button>
          <button type="button" className="pill-btn primary" disabled={isRunning} onClick={handleSubmit}>
            {isRunning ? 'Exporting 导出中…' : 'Start Export 开始导出'}
          </button>
        </div>
      </div>
    </div>
  );
};
