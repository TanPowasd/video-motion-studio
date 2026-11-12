import React from 'react';
import type { Node, Scene } from '../../core/model.js';
import { Icon } from '../Icons.js';
import type { useWorkbenchController } from '../state/workbench-controller.js';
import type { StudioTab } from '../studio/types.js';
import type { StudioMode } from '../studio-ui/model.js';

type ControllerValues = ReturnType<typeof useWorkbenchController>;

export function CanvasStageToolbar({
  workspace,
  mode,
  paintColor,
  setPaintColor,
  brush,
  setBrush,
  hold,
  setHold,
  onion,
  setOnion,
  codePath,
  selectedIds,
  saving,
  scenes,
  sceneId,
  node,
  codeBusy,
  codeDirty,
  codeBase,
  previewMedia,
  setPreviewMedia,
  previewQuality,
  setPreviewQuality,
  visualCheckBusy,
  playing,
  addNode,
  editStructure,
  createRepeated,
  createSharedScene,
  insertSharedScene,
  setPlaying,
  setStudioTab,
  openInspector,
  onOpenGlyphPanel,
  switchMode,
  checkCode,
  checkVisual,
}: {
  workspace: ControllerValues['workspace'];
  mode: StudioMode;
  paintColor: string;
  setPaintColor: ControllerValues['setPaintColor'];
  brush: number;
  setBrush: ControllerValues['setBrush'];
  hold: number;
  setHold: ControllerValues['setHold'];
  onion: boolean;
  setOnion: ControllerValues['setOnion'];
  codePath: string;
  selectedIds: string[];
  saving: boolean;
  scenes: Scene[];
  sceneId: string;
  node: Node | undefined;
  codeBusy: boolean;
  codeDirty: boolean;
  codeBase: ControllerValues['codeBase'];
  previewMedia: ControllerValues['previewMedia'];
  setPreviewMedia: ControllerValues['setPreviewMedia'];
  previewQuality: number;
  setPreviewQuality: ControllerValues['setPreviewQuality'];
  visualCheckBusy: boolean;
  playing: boolean;
  addNode: ControllerValues['addNode'];
  editStructure: ControllerValues['editStructure'];
  createRepeated: ControllerValues['createRepeated'];
  createSharedScene: ControllerValues['createSharedScene'];
  insertSharedScene: ControllerValues['insertSharedScene'];
  setPlaying: ControllerValues['setPlaying'];
  setStudioTab: (tab: StudioTab | undefined) => void;
  openInspector: (tab?: 'properties' | 'effects' | 'animation') => void;
  onOpenGlyphPanel: () => void;
  switchMode: (mode: StudioMode) => void;
  checkCode: ControllerValues['checkCode'];
  checkVisual: ControllerValues['checkVisual'];
}) {
  return (
    <div className="canvas-toolbar">
      <div className="tool-group">
        {workspace === 'drawing' ? (
          <>
            <Icon name="brush" />
            <input
              aria-label="笔刷颜色"
              type="color"
              value={paintColor}
              onChange={(e) => setPaintColor(e.target.value)}
            />
            <label>
              笔刷{' '}
              <input
                aria-label="笔刷大小"
                type="number"
                value={brush}
                min={1}
                max={100}
                onChange={(e) => setBrush(Number(e.target.value))}
              />
            </label>
            <label>
              持帧{' '}
              <input
                aria-label="持帧帧数"
                type="number"
                value={hold}
                min={1}
                onChange={(e) => setHold(Number(e.target.value))}
              />
            </label>
            <button className={onion ? 'pressed' : ''} onClick={() => setOnion(!onion)}>
              洋葱皮
            </button>
          </>
        ) : workspace === 'code' ? (
          <>
            <Icon name="code" />
            <span>{codePath}</span>
            <span className="tag">TYPESCRIPT</span>
          </>
        ) : (
          <>
            <span className="tool-group-label">添加</span>
            {[
              ['text', 'Text', '文字'],
              ['rect', 'Shape', '形状'],
              ['ellipse', 'Ellipse', '椭圆'],
              ['formula', 'Formula', '公式'],
              ['chart', 'Chart', '图表'],
            ].map(([type, label, name]) => (
              <button
                key={type}
                className="tool-button"
                title={`添加${name}`}
                aria-label={label}
                onClick={() => addNode(type as Node['type'])}
              >
                <Icon name={type === 'formula' ? 'text' : type} size={16} />
                <span>{name}</span>
              </button>
            ))}
            {workspace === 'animation' && (
              <>
                <span className="toolbar-separator" />
                <button
                  title="编组 · Ctrl+G"
                  aria-label="编组"
                  disabled={!selectedIds.length}
                  onClick={() => editStructure('group')}
                >
                  <Icon name="layers" />
                </button>
                <button
                  title="复制图层 · Ctrl+D"
                  aria-label="复制图层"
                  disabled={!selectedIds.length}
                  onClick={() => editStructure('duplicate', { offset: { x: 0, y: 0 } })}
                >
                  <Icon name="copy" />
                </button>
                <button
                  title="从选中图层创建重复器，保留并隐藏来源"
                  aria-label="创建重复器"
                  disabled={!selectedIds.length || saving}
                  onClick={createRepeated}
                >
                  <Icon name="repeat" />
                </button>
                <button
                  title="将选中图层预合成为可复用共享场景"
                  aria-label="生成共享场景"
                  disabled={!selectedIds.length || saving}
                  onClick={createSharedScene}
                >
                  <Icon name="scene" />
                </button>
                <select
                  aria-label="添加共享场景"
                  title="添加已存在的共享场景"
                  value=""
                  disabled={saving}
                  className="scene-place-select"
                  onChange={(e) => {
                    void insertSharedScene(e.target.value);
                  }}
                >
                  <option value="">引用场景…</option>
                  {scenes
                    .filter((s) => s.id !== sceneId)
                    .map((s) => (
                      <option key={s.id} value={s.id}>
                        {s.name}
                      </option>
                    ))}
                </select>
                <button
                  title="删除图层 · Delete"
                  aria-label="删除图层"
                  disabled={!selectedIds.length}
                  onClick={() => editStructure('delete')}
                >
                  <Icon name="delete" />
                </button>
                <button
                  title="上移一层"
                  aria-label="上移图层"
                  disabled={!selectedIds.length}
                  onClick={() => editStructure('order', { direction: 'up' })}
                >
                  <Icon name="up" />
                </button>
                <button
                  title="下移一层"
                  aria-label="下移图层"
                  disabled={!selectedIds.length}
                  onClick={() => editStructure('order', { direction: 'down' })}
                >
                  <Icon name="down" />
                </button>
              </>
            )}
          </>
        )}
      </div>
      {workspace === 'animation' &&
        (mode === 'effects' || mode === 'type' || mode === 'motion') && (
          <div className="tool-group mode-tools" role="group" aria-label="模式工具">
            <span className="toolbar-separator" />
            {(mode === 'effects'
              ? ([
                  ['graph', '节点图', 'scene'],
                  ['particles', '粒子', 'sparkles'],
                  ['space', '三维', 'cube'],
                  ['storyboard', '转场', 'film'],
                  ['review', '画面检查', 'eye'],
                ] as const)
              : mode === 'motion'
                ? ([['motion', '动作模板', 'layers']] as const)
                : ([] as const)
            ).map(([tab, label, icon]) => (
              <button
                key={tab}
                className="tool-button"
                title={label}
                onClick={() => {
                  setPlaying(false);
                  setStudioTab(tab);
                }}
              >
                <Icon name={icon} size={15} />
                <span>{label}</span>
              </button>
            ))}
            {mode === 'effects' && (
              <button
                className="tool-button"
                title="效果堆栈 / 抠像 / 混合"
                onClick={() => openInspector('effects')}
              >
                <Icon name="settings" size={15} />
                <span>效果堆栈</span>
              </button>
            )}
            {mode === 'motion' && (
              <button
                className="tool-button"
                title="关键帧与曲线"
                onClick={() => openInspector('animation')}
              >
                <Icon name="key" size={15} />
                <span>关键帧</span>
              </button>
            )}
            {mode === 'type' && (
              <>
                <button
                  className="tool-button"
                  disabled={node?.type !== 'text'}
                  title="字形面板：覆盖率、拼字、部件"
                  onClick={onOpenGlyphPanel}
                >
                  <span className="tool-glyph">字</span>
                  <span>字形面板</span>
                </button>
                <button
                  className="tool-button"
                  title="逐字动画 / 路径文字"
                  onClick={() => openInspector('animation')}
                >
                  <Icon name="text" size={15} />
                  <span>逐字动画</span>
                </button>
                <button
                  className="tool-button"
                  title="导入 SRT / VTT 字幕（剪辑模式）"
                  onClick={() => switchMode('edit')}
                >
                  <Icon name="film" size={15} />
                  <span>字幕</span>
                </button>
              </>
            )}
          </div>
        )}
      <div className="top-spacer" />
      {workspace === 'code' ? (
        <>
          <button
            className="compact"
            disabled={codeBusy || !codeBase}
            onClick={() => checkCode()}
          >
            {' '}
            {codeBusy ? '检查中…' : '预检代码'}{' '}
          </button>
          <button
            className="primary compact"
            disabled={!codeDirty || codeBusy || !codeBase}
            onClick={() => checkCode(true)}
          >
            保存组件
          </button>
        </>
      ) : (
        <span className="preview-quality">
          <select
            aria-label="素材预览方式"
            value={previewMedia}
            onChange={(e) => setPreviewMedia(e.target.value as 'auto' | 'original')}
          >
            <option value="auto">代理优先</option>
            <option value="original">原始素材</option>
          </select>
          <span />
          <select
            aria-label="预览质量"
            value={previewQuality}
            onChange={(e) => setPreviewQuality(Number(e.target.value))}
          >
            {[480, 720, 960, 1280, 1920].map((width) => (
              <option key={width} value={width}>
                稳定预览 · {width}px
              </option>
            ))}
          </select>
        </span>
      )}
      {workspace === 'animation' && (
        <button className="compact" disabled={visualCheckBusy || playing} onClick={checkVisual}>
          {visualCheckBusy ? '画面检查中…' : '检查画面'}
        </button>
      )}
    </div>
  );
}
