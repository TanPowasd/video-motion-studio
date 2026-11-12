import React, { lazy, Suspense } from 'react';
import type { Project, Sequence } from '../../core/model.js';
import type { VideoExportSettings } from '../../core/video-export-schema.js';
import { copyText } from '../copy-text.js';
import { Icon } from '../Icons.js';
import type { useWorkbenchController } from '../state/workbench-controller.js';
import { THEME_TOGGLE_KEYS } from '../theme.js';
import { ThemeSwitch } from '../ThemeSwitch.js';
import { Field } from './WorkbenchFields.js';

type ControllerValues = ReturnType<typeof useWorkbenchController>;

const VideoEncodeFields = lazy(() =>
  import('../VideoEncodeFields.js').then((m) => ({ default: m.VideoEncodeFields })),
);

export function WorkbenchDiagnosticsBanner({
  state,
  run,
}: {
  state: NonNullable<ControllerValues['state']>;
  run: ControllerValues['run'];
}) {
  if (state.diagnostics.length === 0 && state.conflicts.length === 0) return null;
  return (
    <div className="diagnostics">
      <strong>{state.conflicts.length ? '文件冲突' : '工程诊断'}</strong>
      {state.conflicts.map((c, i) => (
        <div key={i}>
          <span>
            {c.file} {c.path}
          </span>
          <button onClick={() => run('resolve', { index: i, choice: 'ours' })}>
            保留界面版本
          </button>
          <button onClick={() => run('resolve', { index: i, choice: 'theirs' })}>
            采用文件版本
          </button>
        </div>
      ))}
      {state.diagnostics.map((d, i) => (
        <p key={i}>
          {d.code}: {d.message}
        </p>
      ))}
    </div>
  );
}

export function WorkbenchSystemModal({
  modal,
  setModal,
  state,
  project,
  sequence,
  fps,
  format,
  setFormat,
  exportPath,
  setExportPath,
  exportGpu,
  setExportGpu,
  videoExport,
  setVideoExport,
  stateRef,
  run,
  transact,
  setJobs,
}: {
  modal: NonNullable<ControllerValues['modal']>;
  setModal: ControllerValues['setModal'];
  state: NonNullable<ControllerValues['state']>;
  project: Project;
  sequence: Sequence;
  fps: number;
  format: string;
  setFormat: ControllerValues['setFormat'];
  exportPath: string;
  setExportPath: ControllerValues['setExportPath'];
  exportGpu: string;
  setExportGpu: ControllerValues['setExportGpu'];
  videoExport: VideoExportSettings | undefined;
  setVideoExport: React.Dispatch<React.SetStateAction<VideoExportSettings | undefined>>;
  stateRef: ControllerValues['stateRef'];
  run: ControllerValues['run'];
  transact: ControllerValues['transact'];
  setJobs: ControllerValues['setJobs'];
}) {
  return (
    <div className="modal-backdrop" onClick={() => setModal(undefined)}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <button
          className="modal-close"
          aria-label="Close dialog"
          onClick={() => setModal(undefined)}
        >
          <Icon name="close" />
        </button>
        {modal === 'export' ? (
          <>
            <span className="eyebrow">让想法成为影片</span>
            <h2>导出你的作品</h2>
            <p>基于固定工程版本，在本地渲染。</p>
            <label className="modal-field">
              格式
              <select
                value={format}
                onChange={(e) => {
                  setFormat(e.target.value);
                  setExportPath(
                    `${state.root}/exports/${e.target.value === 'png' ? 'frames' : `video.${e.target.value}`}`,
                  );
                }}
              >
                <option value="mp4">MP4 视频</option>
                <option value="png">PNG 图像序列</option>
                <option value="wav">WAV 音频</option>
              </select>
            </label>
            <label className="modal-field">
              输出路径
              <input value={exportPath} onChange={(e) => setExportPath(e.target.value)} />
            </label>
            <label className="modal-field">
              特效渲染设备
              <select
                aria-label="导出渲染设备"
                value={exportGpu}
                onChange={(e) => setExportGpu(e.target.value)}
              >
                <option value="auto">自动选择</option>
                <option value="cpu">CPU</option>
                <option value="gpu">要求硬件 GPU</option>
              </select>
            </label>
            {format === 'mp4' && (
              <Suspense fallback={null}>
                <VideoEncodeFields
                  value={videoExport ?? project.videoExport ?? {}}
                  saved={project.videoExport}
                  onChange={setVideoExport}
                  run={run}
                  transact={transact}
                />
              </Suspense>
            )}
            <div className="export-summary">
              <span>
                分辨率
                <strong>
                  {project.width} × {project.height}
                </strong>
              </span>
              <span>
                时长<strong>{(sequence.duration / fps).toFixed(1)} sec</strong>
              </span>
              <span>
                帧率<strong>{fps.toFixed(2)} fps</strong>
              </span>
            </div>
            <button
              className="primary modal-primary"
              onClick={async () => {
                const result = await run('render', {
                  output: exportPath,
                  format,
                  gpu: exportGpu,
                  ...(format === 'mp4' ? (videoExport ?? project.videoExport ?? {}) : {}),
                  revision: stateRef.current?.snapshot.revision,
                  ...(sequence.workArea
                    ? { start: sequence.workArea.start, end: sequence.workArea.end }
                    : {}),
                });
                if (result) {
                  setJobs((j) => [...j, result]);
                  setModal(undefined);
                }
              }}
            >
              <Icon name="export" />
              开始本地渲染
            </button>
          </>
        ) : modal === 'connect' ? (
          <>
            <span className="eyebrow">外部工具</span>
            <h2>连接你的 agent</h2>
            <p>
              外部 agent 可以直接修改工程文件，也可通过本地 MCP 检查工程、执行编辑并获取画面。
            </p>
            <pre>
              {JSON.stringify(
                {
                  mcpServers: {
                    vmotion: state.connection,
                  },
                },
                null,
                2,
              )}
            </pre>
            <button className="secondary" onClick={() => copyText(state.root)}>
              复制工程路径
            </button>
          </>
        ) : (
          <>
            <span className="eyebrow">工程设置</span>
            <h2>工程画布</h2>
            <Field
              label="宽度"
              value={project.width}
              onChange={(v) => transact([{ type: 'updateProject', patch: { width: v } }])}
            />
            <Field
              label="高度"
              value={project.height}
              onChange={(v) => transact([{ type: 'updateProject', patch: { height: v } }])}
            />
            <Field
              label="FPS numerator"
              value={project.fps.num}
              onChange={(v) =>
                transact([{ type: 'updateProject', patch: { fps: { ...project.fps, num: v } } }])
              }
            />
            <Field
              label="FPS denominator"
              value={project.fps.den}
              onChange={(v) =>
                transact([{ type: 'updateProject', patch: { fps: { ...project.fps, den: v } } }])
              }
            />
            <Field
              label="序列帧数"
              value={sequence.duration}
              onChange={(v) =>
                transact([
                  { type: 'updateSequence', sequenceId: sequence.id, patch: { duration: v } },
                ])
              }
            />
            <p>SDR · sRGB · 48 kHz audio</p>
            <p>新建或打开其他工程请使用顶部项目入口（Ctrl+N / Ctrl+O）。</p>
            <div className="settings-appearance">
              <h3>界面外观</h3>
              <ThemeSwitch />
              <small>
                只影响本机界面，不写入工程；画面内容不随主题变化。{THEME_TOGGLE_KEYS} 切换亮色 /
                暗色。
              </small>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
