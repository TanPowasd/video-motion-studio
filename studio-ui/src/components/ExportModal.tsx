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
  { id: 'mp4', label: '视频 MP4' },
  { id: 'glb', label: '3D 模型 / Blender' },
  { id: 'music', label: 'MIDI 与分轨音频' },
  { id: 'nle', label: '非编 FCPXML / OTIO' },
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
      resolution === '4k'
        ? { width: 3840, height: 2160 }
        : resolution === '720p'
          ? { width: 1280, height: 720 }
          : { width: 1920, height: 1080 };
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
      <div className="modal-card" style={{ width: 'min(620px, 94vw)' }} onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true" aria-label="导出与跨软件交付">
        <div className="modal-header">
          <div className="modal-title">
            <ExportIcon size={15} />
            <span>导出与跨软件交付</span>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="关闭">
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
                style={{ flex: 1 }}
                onClick={() => setTarget(t.id)}
              >
                {t.label}
              </button>
            ))}
          </div>

          {target === 'mp4' && (
            <div className="card" style={{ border: '1px solid var(--border-subtle)', borderRadius: 3 }}>
              <div className="card-title">
                <span>GPU 硬件加速视频编码</span>
                <span className="tag green">-14 LUFS AAC</span>
              </div>
              <div className="field-grid-2">
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div className="card-sub">编码器（自动探测硬件）</div>
                  <select className="select-input" value={codec} onChange={(e) => setCodec(e.target.value as typeof codec)}>
                    <option value="h264_hw">H.264 (NVENC / QSV / AMF)</option>
                    <option value="hevc_hw">HEVC H.265 (硬件)</option>
                    <option value="av1_hw">AV1 (硬件)</option>
                    <option value="libx264">x264 (确定性 CPU 回退)</option>
                  </select>
                </div>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div className="card-sub">质量档位</div>
                  <select className="select-input" value={speedPreset} onChange={(e) => setSpeedPreset(e.target.value as typeof speedPreset)}>
                    <option value="fast">极速预览</option>
                    <option value="balanced">均衡交付</option>
                    <option value="quality">高码率母带</option>
                  </select>
                </div>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div className="card-sub">输出分辨率</div>
                  <select className="select-input" value={resolution} onChange={(e) => setResolution(e.target.value as typeof resolution)}>
                    <option value="1080p">1920 × 1080 (1080p)</option>
                    <option value="4k">3840 × 2160 (4K UHD)</option>
                    <option value="720p">1280 × 720 (720p 代理)</option>
                  </select>
                </div>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div className="card-sub">导出区间</div>
                  <select className="select-input" value={rangeMode} onChange={(e) => setRangeMode(e.target.value as typeof rangeMode)}>
                    <option value="full">完整时间线 ({project.durationSec}s)</option>
                    <option value="inout">工作选区 (入点-出点)</option>
                  </select>
                </div>
              </div>
            </div>
          )}

          {target === 'glb' && (
            <div className="card" style={{ border: '1px solid var(--border-subtle)', borderRadius: 3 }}>
              <div className="card-title">
                <span>无损 glTF 2.0 二进制模型 (.glb)</span>
                <span className="tag violet">蒙皮 + PBR + Morph</span>
              </div>
              <label className="field-row" style={{ cursor: 'pointer' }}>
                <span>包含骨骼权重蒙皮与多段关键帧动画</span>
                <input type="checkbox" checked={includeAnimations} onChange={(e) => setIncludeAnimations(e.target.checked)} />
              </label>
              <label className="field-row" style={{ cursor: 'pointer' }}>
                <span>附带一键导入脚本 import_to_blender.py（自动灯光与相机）</span>
                <input type="checkbox" checked={includeBlenderPy} onChange={(e) => setIncludeBlenderPy(e.target.checked)} />
              </label>
            </div>
          )}

          {target === 'music' && (
            <div className="card" style={{ border: '1px solid var(--border-subtle)', borderRadius: 3 }}>
              <div className="card-title">
                <span>多轨 MIDI 与分轨音频导出</span>
                <span className="tag cyan">48kHz 确定性</span>
              </div>
              <label className="field-row" style={{ cursor: 'pointer' }}>
                <span>导出标准多轨 MIDI 文件 (.mid)</span>
                <input type="checkbox" checked={includeMidi} onChange={(e) => setIncludeMidi(e.target.checked)} />
              </label>
              <label className="field-row" style={{ cursor: 'pointer' }}>
                <span>导出逐轨 Stems WAV 与 -14 LUFS 母带 WAV</span>
                <input type="checkbox" checked={includeStems} onChange={(e) => setIncludeStems(e.target.checked)} />
              </label>
            </div>
          )}

          {target === 'nle' && (
            <div className="card" style={{ border: '1px solid var(--border-subtle)', borderRadius: 3 }}>
              <div className="card-title">
                <span>专业非编时间线互通（Premiere / DaVinci / FCP）</span>
              </div>
              <select className="select-input" value={nleFormat} onChange={(e) => setNleFormat(e.target.value as 'fcpxml' | 'otio')}>
                <option value="fcpxml">FCPXML v1.10 (.fcpxml) — DaVinci / FCP / PR</option>
                <option value="otio">OpenTimelineIO (.otio) — 通用影视管线</option>
              </select>
              <div className="card-sub">保留多轨剪辑点、J/L-Cut 音画错切、标记点、变速与源时间码。</div>
            </div>
          )}

          <div className="field-row mono card-sub">
            <span>输出路径：{defaultPath()}</span>
          </div>

          {progress && (
            <div className="card" style={{ border: '1px solid var(--border-subtle)', borderRadius: 3 }}>
              <div className="card-title">
                <span>{progress.message}</span>
                <div style={{ display: 'flex', gap: 6 }}>
                  {progress.encoderUsed && <span className="tag cyan mono">{progress.encoderUsed}</span>}
                  {progress.determinismMaxDiff !== undefined && (
                    <span className={`tag ${progress.determinismMaxDiff === 0 ? 'green' : 'crimson'} mono`}>
                      max_diff = {progress.determinismMaxDiff}
                    </span>
                  )}
                </div>
              </div>
              <div style={{ width: '100%', height: 6, background: 'var(--bg-input)', borderRadius: 99, overflow: 'hidden' }}>
                <div
                  style={{
                    width: `${Math.round(progress.progress * 100)}%`,
                    height: '100%',
                    background: progress.status === 'done' ? 'var(--accent-teal)' : 'var(--accent-blue)',
                    transition: 'width 160ms linear',
                  }}
                />
              </div>
            </div>
          )}
        </div>

        <div className="modal-footer">
          <button type="button" className="pill-btn" onClick={onClose}>
            关闭
          </button>
          <button type="button" className="pill-btn primary" disabled={isRunning} onClick={handleSubmit}>
            {isRunning ? '导出中…' : '开始导出'}
          </button>
        </div>
      </div>
    </div>
  );
};
