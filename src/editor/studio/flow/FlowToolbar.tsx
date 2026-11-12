import React, { useState } from 'react';
import type { FlowNode } from '../../../core/flow-schema.js';
import { Icon } from '../../Icons.js';
import { PanelIntro, SelectControl } from '../Controls.js';
import {
  PIPELINE_NODE_CATALOG,
  pipelineCategoryColorVar,
  type FlowOutlineView,
} from './flow-helpers.js';

export type FlowActionRunner = (
  label: string,
  params: Record<string, unknown>,
  after?: (plan: any) => void,
) => void;

export function FlowEmptyState({
  projectName,
  activeSeqId,
  activeSeqName,
  busyMsg,
  errorMsg,
  onRunAction,
  onFlowCreated,
  onOpenComfyCanvas,
  onOpenTemplateModal,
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
  onOpenTemplateModal: (initialTab: 'library' | 'import' | 'export') => void;
}) {
  return (
    <div className="flow-panel">
      <PanelIntro title="全片级自由创作流水线画布 (Scene-Flow Pipeline)">
        在 2D 无限自由画布上将分镜脚本、风格/音色/包装锁、生图/生视频/TTS 生成节点与可编程 JSX 场景自由连线，实时编译挂载到传统时间轴，并支持导出 .vmpack 跨工程复用固定风格。
      </PanelIntro>
      {errorMsg && (
        <p className="studio-error" role="alert">
          {errorMsg}
        </p>
      )}
      <div className="flow-empty-cards">
        <div className="flow-empty-card">
          <Icon name="sparkles" size={22} />
          <strong>新建固定风格系列流水线母版</strong>
          <p>
            一键生成「① 本期可变分镜输入区 + ② 画风/音色/花字/BGM 锁死区 + ③ 生图/TTS/镜头合成与序列输出」自由节点管线并实时挂载。
          </p>
          <button
            type="button"
            className="primary"
            disabled={Boolean(busyMsg)}
            onClick={() =>
              onRunAction(
                '正在创建全片创作流水线…',
                {
                  action: {
                    op: 'init',
                    flowId: activeSeqId || 'main',
                    name: `${projectName} 创作流水线`,
                    preset: 'series-pipeline',
                    split: true,
                    mountSequenceId: activeSeqId,
                  },
                },
                (plan) => onFlowCreated(plan?.flowPath, 'ep-script'),
              )
            }
          >
            {busyMsg || '新建固定风格系列流水线'}
          </button>
        </div>

        <div className="flow-empty-card">
          <Icon name="cube" size={22} />
          <strong>从系列母版库 / .vmpack 导入分集</strong>
          <p>
            直接选用已保存的栏目母版或导入便携 .vmpack 包，保留全部锁死画风垫图、克隆干声与包装，只需填入新一期台词表。
          </p>
          <button
            type="button"
            className="secondary"
            disabled={Boolean(busyMsg)}
            onClick={() => onOpenTemplateModal('library')}
          >
            浏览母版库 / 导入 .vmpack
          </button>
        </div>

        <div className="flow-empty-card">
          <Icon name="repeat" size={22} />
          <strong>新建自由空白节点画布</strong>
          <p>
            创建仅含「成片序列输出」节点的 2D 空白自由画布，按你的工作流自由拖线拼装任意输入、生成模型与可编程场景分支。
          </p>
          <button
            type="button"
            className="secondary"
            disabled={Boolean(busyMsg)}
            onClick={() =>
              onRunAction(
                '正在创建空白节点画布…',
                {
                  action: {
                    op: 'init',
                    flowId: activeSeqId || 'main',
                    name: `${projectName} 自由画布`,
                    preset: 'blank-canvas',
                    split: true,
                    mountSequenceId: activeSeqId,
                  },
                },
                (plan) => onFlowCreated(plan?.flowPath, 'seq-out'),
              )
            }
          >
            新建自由空白画布
          </button>
        </div>

        <div className="flow-empty-card">
          <Icon name="film" size={22} />
          <strong>从时间轴拆分 / 管理生成配方</strong>
          <p>
            把当前序列「{activeSeqName ?? '主序列'}」无损拆分为独立胶囊，或直接进入 ComfyUI / 本地 TTS 配方与槽位映射器。
          </p>
          <div className="flow-toolbar-actions">
            <button
              type="button"
              className="secondary"
              disabled={Boolean(busyMsg) || !activeSeqId}
              onClick={() =>
                onRunAction(
                  '正在拆分当前时间轴…',
                  { action: { op: 'fromSequence', sequenceId: activeSeqId, split: true, mount: true } },
                  (plan) => onFlowCreated(plan?.flowPath),
                )
              }
            >
              从时间轴拆分
            </button>
            <button
              type="button"
              className="secondary"
              disabled={Boolean(busyMsg)}
              onClick={onOpenComfyCanvas}
            >
              配方与槽位管理
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

const CATEGORY_TITLES: Record<string, string> = {
  'episode-input': '① 输入源节点',
  'style-lock': '② 风格、音色与包装锁',
  generative: '③ 生成模型节点',
  programmable: '④ 可编程场景与镜头合成',
  output: '⑤ 序列汇聚输出',
};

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
  onAddNode,
  onOpenComfyCanvas,
  onOpenTemplateModal,
  onOpenEpisodeFill,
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
  onAddNode: (kind: FlowNode['type']) => void;
  onOpenComfyCanvas: () => void;
  onOpenTemplateModal: (initialTab: 'library' | 'import' | 'export') => void;
  onOpenEpisodeFill: () => void;
}) {
  const [addMenuOpen, setAddMenuOpen] = useState(false);

  const groupedCatalog = [
    'episode-input',
    'style-lock',
    'generative',
    'programmable',
    'output',
  ].map((cat) => ({
    cat,
    title: CATEGORY_TITLES[cat] ?? cat,
    entries: PIPELINE_NODE_CATALOG.filter((e) => e.category === cat),
  }));

  return (
    <div className="flow-toolbar">
      <div className="flow-toolbar-actions">
        <SelectControl
          label="当前流水线"
          value={selectedFlowPath}
          options={flowFiles.map((f) => [f, f] as [string, string])}
          onChange={onSelectFlowPath}
        />
        <div className="flow-add-popover-anchor">
          <button
            type="button"
            className="primary"
            disabled={Boolean(busyMsg)}
            onClick={() => setAddMenuOpen((v) => !v)}
          >
            + 添加节点 ▾
          </button>
          {addMenuOpen && (
            <div className="flow-add-popover" role="menu">
              {groupedCatalog.map((grp) => (
                <div key={grp.cat} className="flow-add-group">
                  <div
                    className="flow-add-group-title"
                    style={{ color: pipelineCategoryColorVar(grp.cat as any) }}
                  >
                    {grp.title}
                  </div>
                  {grp.entries.map((entry) => (
                    <button
                      key={entry.type}
                      type="button"
                      className="flow-add-item"
                      onClick={() => {
                        setAddMenuOpen(false);
                        onAddNode(entry.type);
                      }}
                    >
                      <strong>{entry.label}</strong>
                      <small>{entry.shortHint}</small>
                    </button>
                  ))}
                </div>
              ))}
              {!outline.isGraph && (
                <div className="flow-add-group">
                  <div className="flow-add-group-title">传统胶囊节点</div>
                  {(
                    [
                      ['shot', '单镜胶囊 (Shot)'],
                      ['transcript-cut', '口播粗剪 (Transcript)'],
                      ['beat-cut', '节拍快剪 (Beat-Cut)'],
                      ['broll-overlay', '空镜覆叠 (B-Roll)'],
                    ] as Array<[FlowNode['type'], string]>
                  ).map(([t, lbl]) => (
                    <button
                      key={t}
                      type="button"
                      className="flow-add-item"
                      onClick={() => {
                        setAddMenuOpen(false);
                        onAddNode(t);
                      }}
                    >
                      <strong>{lbl}</strong>
                    </button>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      </div>

      <div className="flow-status-chips">
        {outline.templateOrigin && (
          <span className="flow-chip template-origin" title={`Content Hash: ${outline.templateOrigin.contentHash}`}>
            母版: {outline.templateOrigin.name} v{outline.templateOrigin.version}
          </span>
        )}
        <span className="flow-chip">
          {outline.isGraph
            ? `${outline.counts.total} 节点 · ${outline.counts.edges ?? 0} 连线`
            : `${outline.counts.spine} 主干 · ${outline.counts.overlays} 覆叠`}
          {' · '}总长 {outline.durationSeconds.toFixed(1)}s ({outline.durationFrames} 帧)
        </span>
        {(outline.counts.unbakedVisual > 0 || outline.counts.unbakedVoice > 0) && (
          <span className="flow-chip unbaked">
            待生成：{outline.counts.unbakedVisual} 画面 / {outline.counts.unbakedVoice} 语音
          </span>
        )}
        <span className={isMountedOnActive ? 'flow-chip mounted' : 'flow-chip'}>
          {isMountedOnActive ? `实时挂载 → ${activeSeqName ?? activeSeqId}` : '未挂载到序列'}
        </span>
      </div>

      <div className="flow-toolbar-actions">
        {(outline.episodeInputs?.length ?? 0) > 0 && (
          <button
            type="button"
            className="secondary"
            disabled={Boolean(busyMsg)}
            onClick={onOpenEpisodeFill}
          >
            本期快速填词
          </button>
        )}
        <button
          type="button"
          className="secondary"
          disabled={Boolean(busyMsg)}
          onClick={() => onOpenTemplateModal('library')}
        >
          系列模板库 / .vmpack
        </button>
        {outline.isGraph && (
          <button
            type="button"
            className="secondary"
            disabled={Boolean(busyMsg)}
            onClick={() =>
              onRunAction('正在自动规整节点布局…', {
                flowPath: outline.flowPath,
                action: { op: 'autoLayout' },
              })
            }
          >
            自动排版
          </button>
        )}
        <button
          type="button"
          className="secondary"
          disabled={Boolean(busyMsg)}
          onClick={onOpenComfyCanvas}
        >
          配方与引擎
        </button>
        {activeSeqId && (
          <button
            type="button"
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
            {isMountedOnActive ? '解除挂载' : '挂载时间轴'}
          </button>
        )}
        {activeSeqId && isMountedOnActive && (
          <button
            type="button"
            className="secondary"
            disabled={Boolean(busyMsg)}
            onClick={() =>
              onRunAction('正在烘焙为普通轨道…', {
                flowPath: outline.flowPath,
                action: { op: 'bakeSequence', sequenceId: activeSeqId, keepFlowFiles: true },
              })
            }
          >
            固化为轨道
          </button>
        )}
      </div>
    </div>
  );
}
