import React from 'react';
import { Icon } from '../../Icons.js';
import { PanelIntro, SelectControl } from '../Controls.js';
import { createStarterNode, type FlowOutlineView } from './flow-helpers.js';

export type FlowActionRunner = (
  label: string,
  params: Record<string, unknown>,
  after?: (plan: any) => void,
) => void;

export function FlowEmptyState({
  projectName,
  firstSceneId,
  activeSeqId,
  activeSeqName,
  busyMsg,
  errorMsg,
  onRunAction,
  onFlowCreated,
  onOpenComfyCanvas,
}: {
  projectName: string;
  firstSceneId: string;
  activeSeqId?: string;
  activeSeqName?: string;
  busyMsg: string;
  errorMsg: string;
  onRunAction: FlowActionRunner;
  onFlowCreated: (flowPath: string | undefined, starterNodeId?: string) => void;
  onOpenComfyCanvas: () => void;
}) {
  return (
    <div className="flow-panel">
      <PanelIntro title="场景流编排 (Scene-Flow)">
        不用生成式 AI 也能高效使用：将工程拆分为零帧号耦合的独立镜头胶囊（nodes/*.json），实时编译并挂载到传统时间轴。人类照常拖拽时间轴，AI 对点只改单个 ~25 行胶囊文件。
      </PanelIntro>
      {errorMsg && (
        <p className="studio-error" role="alert">
          {errorMsg}
        </p>
      )}
      <div className="flow-empty-cards">
        <div className="flow-empty-card">
          <Icon name="film" size={22} />
          <strong>将当前时间轴拆分为场景流</strong>
          <p>
            一键把序列「{activeSeqName ?? '主序列'}」的镜头、配音与背景音乐无损拆分为独立胶囊目录，并开启双向实时挂载。
          </p>
          <button
            className="primary"
            disabled={Boolean(busyMsg) || !activeSeqId}
            onClick={() =>
              onRunAction(
                '正在拆分当前时间轴…',
                { action: { op: 'fromSequence', sequenceId: activeSeqId, split: true, mount: true } },
                (plan) => onFlowCreated(plan?.flowPath),
              )
            }
          >
            {busyMsg || '从当前时间轴拆分'}
          </button>
        </div>
        <div className="flow-empty-card">
          <Icon name="repeat" size={22} />
          <strong>新建空白拆分场景流</strong>
          <p>
            创建 components/flows/main/flow.json 与首个独立镜头胶囊，可随时接入语音跟随、口播粗剪与 ComfyUI 节点子图。
          </p>
          <button
            className="secondary"
            disabled={Boolean(busyMsg)}
            onClick={() => {
              const starter = createStarterNode('shot', 0, firstSceneId, '', 'shot-01');
              onRunAction(
                '正在创建场景流…',
                {
                  action: {
                    op: 'init',
                    flowId: activeSeqId || 'main',
                    name: `${projectName} 场景流`,
                    split: true,
                    mountSequenceId: activeSeqId,
                    nodes: [starter],
                  },
                },
                (plan) => onFlowCreated(plan?.flowPath, String(starter.id)),
              );
            }}
          >
            {busyMsg || '新建空白场景流'}
          </button>
        </div>
        <div className="flow-empty-card">
          <Icon name="sliders" size={22} />
          <strong>打开 ComfyUI 动态节点画布</strong>
          <p>
            无需预先创建场景流也可直接导入 ComfyUI PNG/JSON、搜索自定义节点、生成生图 / 生视频 / 本地 TTS 资产。
          </p>
          <button className="secondary" disabled={Boolean(busyMsg)} onClick={onOpenComfyCanvas}>
            打开 ComfyUI 节点画布
          </button>
        </div>
      </div>
    </div>
  );
}

export function FlowToolbar({
  selectedFlowPath,
  flowFiles,
  onSelectFlowPath,
  outline,
  activeSeqId,
  activeSeqName,
  isMountedOnActive,
  busyMsg,
  onRunAction,
  onOpenComfyCanvas,
}: {
  selectedFlowPath: string;
  flowFiles: string[];
  onSelectFlowPath: (next: string) => void;
  outline: FlowOutlineView;
  activeSeqId?: string;
  activeSeqName?: string;
  isMountedOnActive: boolean;
  busyMsg: string;
  onRunAction: FlowActionRunner;
  onOpenComfyCanvas: () => void;
}) {
  return (
    <div className="flow-toolbar">
      <SelectControl
        label="当前场景流"
        value={selectedFlowPath}
        options={flowFiles.map((f) => [f, f] as [string, string])}
        onChange={onSelectFlowPath}
      />
      <div className="flow-status-chips">
        <span className="flow-chip">
          {outline.split ? '已拆分胶囊 (nodes/*.json)' : '单文件模式 (.flow.json)'}
        </span>
        <span className="flow-chip">
          {outline.counts.spine} 主干 · {outline.counts.overlays} 覆叠 · 总长{' '}
          {outline.durationSeconds.toFixed(1)}s ({outline.durationFrames} 帧)
        </span>
        {(outline.counts.unbakedVisual > 0 || outline.counts.unbakedVoice > 0) && (
          <span className="flow-chip unbaked">
            待烘焙：{outline.counts.unbakedVisual} 画面 / {outline.counts.unbakedVoice} 语音
          </span>
        )}
        <span className={isMountedOnActive ? 'flow-chip mounted' : 'flow-chip'}>
          {isMountedOnActive ? `已实时挂载 → ${activeSeqName ?? activeSeqId}` : '未挂载到当前序列'}
        </span>
      </div>
      <div className="flow-toolbar-actions">
        <button className="secondary" disabled={Boolean(busyMsg)} onClick={onOpenComfyCanvas}>
          ComfyUI 节点画布
        </button>
        <button
          className="secondary"
          disabled={Boolean(busyMsg)}
          onClick={() =>
            onRunAction(
              outline.split ? '正在打包为单文件…' : '正在拆分为独立胶囊…',
              { flowPath: outline.flowPath, action: outline.split ? { op: 'pack' } : { op: 'split' } },
              (plan) => {
                if (plan?.flowPath) onSelectFlowPath(plan.flowPath);
              },
            )
          }
        >
          {outline.split ? '打包单文件' : '拆分为胶囊'}
        </button>
        {activeSeqId && (
          <button
            className="secondary"
            disabled={Boolean(busyMsg)}
            onClick={() =>
              onRunAction(
                isMountedOnActive ? '正在解除时间轴挂载…' : '正在挂载到时间轴…',
                {
                  flowPath: outline.flowPath,
                  action: { op: 'mountSequence', sequenceId: activeSeqId, unmount: isMountedOnActive },
                },
              )
            }
          >
            {isMountedOnActive ? '解除挂载' : '挂载到时间轴'}
          </button>
        )}
        {activeSeqId && isMountedOnActive && (
          <button
            className="secondary"
            disabled={Boolean(busyMsg)}
            onClick={() =>
              onRunAction('正在烘焙为静态时间轴…', {
                flowPath: outline.flowPath,
                action: { op: 'bakeSequence', sequenceId: activeSeqId, keepFlowFiles: true },
              })
            }
          >
            固化为普通轨道
          </button>
        )}
      </div>
    </div>
  );
}
