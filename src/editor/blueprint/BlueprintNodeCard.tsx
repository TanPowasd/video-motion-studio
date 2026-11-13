import React from 'react';
import type { Asset, Scene } from '../../core/model.js';
import {
  defaultPinValue,
  resolveBlueprintNodePins,
  type BlueprintAiStatus,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintHeaderTone,
  type BlueprintNode,
  type BlueprintPinSpec,
} from '../../core/blueprint/index.js';
import { headerToneClass, pinColorVar, pinTypeLabel } from './ui-model.js';

export function PinGlyph({
  pin,
  connected,
}: {
  pin: BlueprintPinSpec;
  connected: boolean;
}) {
  if (pin.type === 'exec') {
    return (
      <svg className="bp-pin-svg bp-pin-exec" width={14} height={14} viewBox="0 0 14 14" aria-hidden="true">
        <path
          d="M 2 2.2 H 7.8 L 12.6 7 L 7.8 11.8 H 2 Z"
          fill={connected ? 'currentColor' : 'none'}
          stroke="currentColor"
          strokeWidth="1.65"
          strokeLinejoin="round"
        />
      </svg>
    );
  }

  if (pin.isArray) {
    const cells = [0, 1, 2];
    return (
      <svg
        className="bp-pin-svg bp-pin-array"
        width={14}
        height={14}
        viewBox="0 0 14 14"
        style={{ color: pinColorVar(pin.type) }}
        aria-hidden="true"
      >
        {cells.flatMap((r) =>
          cells.map((c) => (
            <rect
              key={`${r}-${c}`}
              x={1.5 + c * 4}
              y={1.5 + r * 4}
              width={2.8}
              height={2.8}
              rx={0.5}
              fill={connected ? 'currentColor' : 'none'}
              stroke="currentColor"
              strokeWidth={connected ? '0.6' : '1.1'}
            />
          )),
        )}
      </svg>
    );
  }

  return (
    <svg
      className="bp-pin-svg bp-pin-scalar"
      width={15}
      height={14}
      viewBox="0 0 15 14"
      style={{ color: pinColorVar(pin.type) }}
      aria-hidden="true"
    >
      <circle
        cx="6.2"
        cy="7"
        r="4.2"
        fill={connected ? 'currentColor' : 'none'}
        stroke="currentColor"
        strokeWidth="1.7"
      />
      {!connected && <circle cx="6.2" cy="7" r="1.2" fill="currentColor" opacity="0.45" />}
      <path d="M 11.4 4.8 L 14.2 7 L 11.4 9.2 Z" fill="currentColor" opacity={connected ? 1 : 0.78} />
    </svg>
  );
}

function ToneIcon({ tone }: { tone: BlueprintHeaderTone }) {
  switch (tone) {
    case 'event':
      return (
        <svg width={13} height={13} viewBox="0 0 14 14" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
          <path d="M7 1.5 12.5 7 7 12.5 1.5 7Z" fill="currentColor" fillOpacity="0.26" />
          <path d="M5.5 4.8 9.2 7 5.5 9.2Z" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'flow':
      return (
        <svg width={13} height={13} viewBox="0 0 14 14" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
          <path d="M2 7h4l2.5-3.5H12M6 7l2.5 3.5H12" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      );
    case 'pure':
      return (
        <svg width={13} height={13} viewBox="0 0 14 14" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
          <circle cx="7" cy="7" r="4.8" />
          <path d="M4.8 7h4.4M7 4.8v4.4" strokeLinecap="round" />
        </svg>
      );
    case 'ai':
      return (
        <svg width={13} height={13} viewBox="0 0 14 14" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true">
          <path d="M7 1.4 8.6 5.4 12.6 7 8.6 8.6 7 12.6 5.4 8.6 1.4 7 5.4 5.4Z" fill="currentColor" fillOpacity="0.28" strokeLinejoin="round" />
        </svg>
      );
    default:
      return <span className="bp-fn-glyph" aria-hidden="true">f</span>;
  }
}

function aiStatusLabel(status: BlueprintAiStatus): string {
  switch (status) {
    case 'dispatched':
      return '已派发 MCP';
    case 'claimed':
      return 'AI 处理中';
    case 'done':
      return '✓ AI 已完成';
    default:
      return '待派发给 AI';
  }
}

export interface BlueprintNodeCardProps {
  node: BlueprintNode;
  doc: BlueprintDocument;
  graph: BlueprintGraph;
  resolveExternal: (path: string) => BlueprintDocument | undefined;
  assets: Asset[];
  scenes: Scene[];
  selected: boolean;
  executed: boolean;
  connectedInPins: Set<string>;
  connectedOutPins: Set<string>;
  compatibleTargetPins?: Set<string>;
  onNodePointerDown: (e: React.PointerEvent, node: BlueprintNode) => void;
  onDoubleClickMacro?: (macroGraphId: string) => void;
  onPinPointerDown: (
    e: React.PointerEvent,
    node: BlueprintNode,
    pin: BlueprintPinSpec,
    direction: 'in' | 'out',
  ) => void;
  onPinPointerUp: (
    e: React.PointerEvent,
    node: BlueprintNode,
    pin: BlueprintPinSpec,
    direction: 'in' | 'out',
  ) => void;
  onUpdatePinDefault: (nodeId: string, pinName: string, value: unknown) => void;
  onChangeSequenceCount?: (nodeId: string, nextCount: number) => void;
  onDispatchAiNode?: (nodeId: string) => void;
}

export const BlueprintNodeCard = React.memo(function BlueprintNodeCard({
  node,
  doc,
  graph,
  resolveExternal,
  assets,
  scenes,
  selected,
  executed,
  connectedInPins,
  connectedOutPins,
  compatibleTargetPins,
  onNodePointerDown,
  onDoubleClickMacro,
  onPinPointerDown,
  onPinPointerUp,
  onUpdatePinDefault,
  onChangeSequenceCount,
  onDispatchAiNode,
}: BlueprintNodeCardProps) {
  const resolved = resolveBlueprintNodePins(node, doc, graph, resolveExternal);
  const { inputs, outputs, title, subtitle, headerTone, isAiRequirement } = resolved;
  const isCompactVarGet = node.type === 'var.get' && inputs.length === 0 && outputs.length === 1;
  const maxRows = Math.max(inputs.length, outputs.length);

  if (isCompactVarGet) {
    const outPin = outputs[0];
    const connected = connectedOutPins.has(outPin.name);
    const compatible = compatibleTargetPins?.has(`out:${outPin.name}`);
    return (
      <div
        className={`bp-node bp-node-varget ${selected ? 'selected' : ''} ${executed ? 'executed' : ''}`}
        style={{
          transform: `translate(${node.x}px, ${node.y}px)`,
          '--bp-var-accent': pinColorVar(outPin.type),
        } as React.CSSProperties}
        data-node-id={node.id}
        onPointerDown={(e) => onNodePointerDown(e, node)}
      >
        <div className="bp-varget-pill">
          <span className="bp-varget-dot" />
          <span className="bp-varget-name">{outPin.label || title}</span>
          <button
            type="button"
            className={`bp-pin-anchor out ${compatible ? 'compatible' : ''}`}
            data-pin-node={node.id}
            data-pin-dir="out"
            data-pin-name={outPin.name}
            title={`${outPin.label} · ${pinTypeLabel(outPin.type, outPin.isArray)}（拖拽连线 / Alt+点击断线）`}
            onPointerDown={(e) => onPinPointerDown(e, node, outPin, 'out')}
            onPointerUp={(e) => onPinPointerUp(e, node, outPin, 'out')}
          >
            <PinGlyph pin={outPin} connected={connected} />
          </button>
        </div>
      </div>
    );
  }

  const renderInlineEditor = (pin: BlueprintPinSpec) => {
    if (
      pin.type === 'exec' ||
      pin.isArray ||
      pin.type === 'struct' ||
      pin.type === 'clip'
    ) {
      return null;
    }
    const rawVal =
      node.pinDefaults[pin.name] !== undefined
        ? node.pinDefaults[pin.name]
        : pin.defaultValue !== undefined
          ? pin.defaultValue
          : defaultPinValue(pin.type, pin.isArray);

    if (pin.type === 'scene') {
      return (
        <select
          className="bp-inline-select"
          value={String(rawVal ?? '')}
          onPointerDown={(e) => e.stopPropagation()}
          onChange={(e) => onUpdatePinDefault(node.id, pin.name, e.target.value)}
        >
          <option value="">（自动场景）</option>
          {scenes
            .filter((s) => !s.still)
            .map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
        </select>
      );
    }

    if (pin.type === 'boolean') {
      return (
        <input
          type="checkbox"
          className="bp-inline-check"
          checked={Boolean(rawVal)}
          onPointerDown={(e) => e.stopPropagation()}
          onChange={(e) => onUpdatePinDefault(node.id, pin.name, e.target.checked)}
        />
      );
    }

    if (pin.options?.length) {
      return (
        <select
          className="bp-inline-select"
          value={String(rawVal ?? pin.options[0])}
          onPointerDown={(e) => e.stopPropagation()}
          onChange={(e) => onUpdatePinDefault(node.id, pin.name, e.target.value)}
        >
          {pin.options.map((opt) => (
            <option key={opt} value={opt}>
              {opt}
            </option>
          ))}
        </select>
      );
    }

    if (pin.type === 'color') {
      const hexVal = typeof rawVal === 'string' && /^#[0-9a-fA-F]{6}$/.test(rawVal) ? rawVal : '#38bdf8'; // theme-ok
      return (
        <input
          type="color"
          className="bp-inline-color"
          value={hexVal}
          onPointerDown={(e) => e.stopPropagation()}
          onChange={(e) => onUpdatePinDefault(node.id, pin.name, e.target.value)}
        />
      );
    }

    if (pin.type === 'int' || pin.type === 'float') {
      return (
        <input
          type="number"
          className="bp-inline-num"
          value={Number.isFinite(Number(rawVal)) ? Number(rawVal) : 0}
          min={pin.min}
          max={pin.max}
          step={pin.step ?? (pin.type === 'int' ? 1 : 0.1)}
          onPointerDown={(e) => e.stopPropagation()}
          onChange={(e) => {
            const parsed = pin.type === 'int' ? parseInt(e.target.value, 10) : parseFloat(e.target.value);
            onUpdatePinDefault(node.id, pin.name, Number.isFinite(parsed) ? parsed : 0);
          }}
        />
      );
    }

    if (pin.type === 'asset') {
      return (
        <select
          className="bp-inline-select bp-inline-asset"
          value={String(rawVal ?? '')}
          onPointerDown={(e) => e.stopPropagation()}
          onChange={(e) => onUpdatePinDefault(node.id, pin.name, e.target.value)}
        >
          <option value="">（无素材）</option>
          {assets.map((a) => (
            <option key={a.id} value={a.id}>
              {a.name}
            </option>
          ))}
        </select>
      );
    }

    if (pin.type === 'string') {
      return (
        <input
          type="text"
          className="bp-inline-text"
          value={String(rawVal ?? '')}
          placeholder={pin.multiline ? '在右侧输入多行提示词…' : '文本…'}
          onPointerDown={(e) => e.stopPropagation()}
          onChange={(e) => onUpdatePinDefault(node.id, pin.name, e.target.value)}
        />
      );
    }

    return null;
  };

  const aiStatus: BlueprintAiStatus = node.aiTask?.status ?? 'pending';
  const aiReqText = (() => {
    const direct = String(node.pinDefaults.requirement ?? '').trim();
    if (direct) return direct;
    if (!isAiRequirement) return '';
    const link = graph.links.find((l) => l.toNodeId === node.id && l.toPin === 'requirement');
    const src = link ? graph.nodes.find((n) => n.id === link.fromNodeId) : undefined;
    if (src?.type === 'var.get' && src.variableName) {
      if (Object.hasOwn(doc.instanceValues, src.variableName)) {
        return String(doc.instanceValues[src.variableName] ?? '').trim();
      }
      const v = doc.variables.find((item) => item.name === src.variableName);
      return String(v?.defaultValue ?? '').trim();
    }
    return '';
  })();

  return (
    <div
      className={[
        'bp-node',
        selected ? 'selected' : '',
        executed ? 'executed' : '',
        isAiRequirement ? 'bp-node-wide bp-node-ai' : '',
      ]
        .filter(Boolean)
        .join(' ')}
      style={{ transform: `translate(${node.x}px, ${node.y}px)` }}
      data-node-id={node.id}
      data-node-type={node.type}
      onPointerDown={(e) => onNodePointerDown(e, node)}
      onDoubleClick={(e) => {
        if (node.type === 'macro.call' && node.macroGraphId && onDoubleClickMacro) {
          e.stopPropagation();
          onDoubleClickMacro(node.macroGraphId);
        }
      }}
    >
      <header className={`bp-node-header ${headerToneClass(headerTone)}`}>
        <span className="bp-node-tone-icon">
          <ToneIcon tone={headerTone} />
        </span>
        <div className="bp-node-titles">
          <strong className="bp-node-title">{title}</strong>
          {subtitle && <span className="bp-node-subtitle">{subtitle}</span>}
        </div>
        {isAiRequirement && (
          <span className={`bp-ai-chip ${aiStatus}`} title="外部 MCP AI 要求节点状态">
            {aiStatusLabel(aiStatus)}
          </span>
        )}
      </header>

      <div className="bp-node-body">
        {Array.from({ length: maxRows }, (_, rowIdx) => {
          const inPin = inputs[rowIdx];
          const outPin = outputs[rowIdx];
          const inConnected = inPin ? connectedInPins.has(inPin.name) : false;
          const outConnected = outPin ? connectedOutPins.has(outPin.name) : false;
          const inCompat = inPin ? compatibleTargetPins?.has(`in:${inPin.name}`) : false;
          const outCompat = outPin ? compatibleTargetPins?.has(`out:${outPin.name}`) : false;

          return (
            <div key={rowIdx} className="bp-pin-row">
              <div className="bp-pin-cell bp-pin-in">
                {inPin && (
                  <>
                    <button
                      type="button"
                      className={`bp-pin-anchor in ${inCompat ? 'compatible' : ''}`}
                      data-pin-node={node.id}
                      data-pin-dir="in"
                      data-pin-name={inPin.name}
                      title={`${inPin.label || inPin.name} · ${pinTypeLabel(inPin.type, inPin.isArray)}（拖拽连线 / Alt+点击断线）`}
                      onPointerDown={(e) => onPinPointerDown(e, node, inPin, 'in')}
                      onPointerUp={(e) => onPinPointerUp(e, node, inPin, 'in')}
                    >
                      <PinGlyph pin={inPin} connected={inConnected} />
                    </button>
                    {inPin.label && <span className="bp-pin-label">{inPin.label}</span>}
                    {!inConnected && renderInlineEditor(inPin)}
                  </>
                )}
              </div>

              <div className="bp-pin-cell bp-pin-out">
                {outPin && (
                  <>
                    {outPin.label && <span className="bp-pin-label">{outPin.label}</span>}
                    <button
                      type="button"
                      className={`bp-pin-anchor out ${outCompat ? 'compatible' : ''}`}
                      data-pin-node={node.id}
                      data-pin-dir="out"
                      data-pin-name={outPin.name}
                      title={`${outPin.label || outPin.name} · ${pinTypeLabel(outPin.type, outPin.isArray)}（拖拽连线 / Alt+点击断线）`}
                      onPointerDown={(e) => onPinPointerDown(e, node, outPin, 'out')}
                      onPointerUp={(e) => onPinPointerUp(e, node, outPin, 'out')}
                    >
                      <PinGlyph pin={outPin} connected={outConnected} />
                    </button>
                  </>
                )}
              </div>
            </div>
          );
        })}

        {node.type === 'flow.sequence' && onChangeSequenceCount && (
          <div className="bp-seq-controls" onPointerDown={(e) => e.stopPropagation()}>
            <button
              type="button"
              className="bp-mini-btn"
              onClick={() => onChangeSequenceCount(node.id, Math.min(12, (node.sequenceCount ?? 2) + 1))}
            >
              + 添加分支引脚
            </button>
            {(node.sequenceCount ?? 2) > 2 && (
              <button
                type="button"
                className="bp-mini-btn"
                onClick={() => onChangeSequenceCount(node.id, Math.max(2, (node.sequenceCount ?? 2) - 1))}
              >
                − 移除末尾
              </button>
            )}
          </div>
        )}

        {node.type === 'macro.call' && node.macroGraphId && (
          <div className="bp-macro-hint">双击进入宏子图编辑</div>
        )}

        {isAiRequirement && (
          <div className="bp-ai-footer" onPointerDown={(e) => e.stopPropagation()}>
            <div className="bp-ai-prompt-snippet">
              {aiReqText || '供外部 MCP AI 读取：在右侧细节面板填写具体画面/动效要求…'}
            </div>
            <div className="bp-ai-footer-bar">
              <span className="bp-ai-target">
                {node.aiTask?.boundSceneId
                  ? `已绑定场景: ${node.aiTask.boundSceneId}`
                  : node.aiTask?.boundComponentPath
                    ? `已绑定组件: ${node.aiTask.boundComponentPath.split('/').at(-1)}`
                    : `交付类型: ${String(node.pinDefaults.deliverable ?? node.aiTask?.deliverable ?? 'modify-scene')}`}
              </span>
              {onDispatchAiNode && aiStatus !== 'done' && (
                <button
                  type="button"
                  className="bp-ai-dispatch-btn"
                  title="将此要求节点连同上下游片段上下文一键派发至 .vmotion/requests/ 供 MCP AI 读取"
                  onClick={() => onDispatchAiNode(node.id)}
                >
                  {aiStatus === 'pending' ? '派发给 MCP' : '重新派发'}
                </button>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
});
