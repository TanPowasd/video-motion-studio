import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  arePipelinePortsCompatible,
  type FlowNode,
  type PipelineEdge,
  type PipelinePortDescriptor,
  type PipelinePortType,
} from '../../../core/flow-schema.js';
import { Icon } from '../../Icons.js';
import { computeWireBezierPath } from '../ComfyGraphCanvas.js';
import {
  findCompatibleNodesForWireDrop,
  pipelineCategoryColorVar,
  pipelinePortColorVar,
  type FlowOutlineNodeItem,
  type FlowOutlineView,
} from './flow-helpers.js';

const NODE_WIDTH = 264;
const PORT_TOP_Y = 42; // 34px header + 8px top padding
const PORT_ROW_H = 24;

interface DragNodeState {
  nodeId: string;
  startClientX: number;
  startClientY: number;
  origX: number;
  origY: number;
  moved: boolean;
}

interface WireDraftState {
  direction: 'from-output' | 'from-input';
  nodeId: string;
  portName: string;
  portType: PipelinePortType;
  anchorX: number;
  anchorY: number;
  cursorX: number;
  cursorY: number;
  moved: boolean;
}

interface QuickCreateState {
  worldX: number;
  worldY: number;
  screenX: number;
  screenY: number;
  direction: 'from-output' | 'from-input';
  sourceNodeId: string;
  sourcePortName: string;
  sourcePortType: PipelinePortType;
}

export interface FlowFreeformCanvasProps {
  outline: FlowOutlineView;
  selectedNodeId: string;
  activeItemByNode: Record<string, string>;
  onChangeActiveItem: (nodeId: string, itemId: string) => void;
  playheadNodeId?: string;
  busyMsg: string;
  onSelectNode: (nodeId: string) => void;
  onToggleLock: (nodeId: string, nextLocked: boolean) => void;
  onLayoutNodes: (positions: Record<string, [number, number]>) => void;
  onConnectPorts: (fromNode: string, fromPort: string, toNode: string, toPort: string) => void;
  onDisconnectEdge: (edge: PipelineEdge) => void;
  onQuickCreateConnectedNode: (args: {
    kind: FlowNode['type'];
    pos: [number, number];
    direction: 'from-output' | 'from-input';
    existingNodeId: string;
    existingPort: string;
    newNodePort: string;
  }) => void;
  onOpenRecipeMapper: (nodeId: string, workflowPath?: string, itemId?: string) => void;
  onRunSingleItem: (nodeId: string, itemId?: string) => void;
  onMoveLegacySpine: (nodeId: string, delta: -1 | 1) => void;
  onRestoreLegacyDraft: (item: FlowOutlineNodeItem) => void;
}

export function FlowFreeformCanvas({
  outline,
  selectedNodeId,
  activeItemByNode,
  onChangeActiveItem,
  playheadNodeId,
  busyMsg,
  onSelectNode,
  onToggleLock,
  onLayoutNodes,
  onConnectPorts,
  onDisconnectEdge,
  onQuickCreateConnectedNode,
  onOpenRecipeMapper,
  onRunSingleItem,
  onMoveLegacySpine,
  onRestoreLegacyDraft,
}: FlowFreeformCanvasProps) {
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const [pan, setPan] = useState<{ x: number; y: number }>(() => ({
    x: outline.viewport?.x ?? 28,
    y: outline.viewport?.y ?? 24,
  }));
  const [zoom, setZoom] = useState<number>(() => outline.viewport?.zoom ?? 0.88);
  const [panning, setPanning] = useState<{
    startClientX: number;
    startClientY: number;
    origPanX: number;
    origPanY: number;
  } | null>(null);

  const [localPositions, setLocalPositions] = useState<Record<string, [number, number]>>({});
  const [dragNode, setDragNode] = useState<DragNodeState | null>(null);
  const [wireDraft, setWireDraft] = useState<WireDraftState | null>(null);
  const [quickCreate, setQuickCreate] = useState<QuickCreateState | null>(null);
  const [hoveredEdgeId, setHoveredEdgeId] = useState<string>('');

  // Clear optimistic drag overrides when revision updates
  useEffect(() => {
    setLocalPositions({});
  }, [outline.revision, outline.flowPath]);

  // Compute effective 2D world coordinates for every node (including legacy spine/overlay flows)
  const resolvedPositions = useMemo(() => {
    const map: Record<string, [number, number]> = {};
    let spineIdx = 0;
    let overlayIdx = 0;
    let draftIdx = 0;
    for (let i = 0; i < outline.items.length; i++) {
      const it = outline.items[i];
      if (localPositions[it.id]) {
        map[it.id] = localPositions[it.id];
      } else if (it.pos) {
        map[it.id] = [it.pos[0], it.pos[1]];
      } else if (it.role === 'spine') {
        map[it.id] = [80 + spineIdx++ * 316, 110];
      } else if (it.role === 'overlay') {
        map[it.id] = [80 + overlayIdx++ * 316, 360];
      } else if (it.role === 'draft') {
        map[it.id] = [80 + draftIdx++ * 316, 560];
      } else {
        map[it.id] = [100 + (i % 4) * 320, 100 + Math.floor(i / 4) * 240];
      }
    }
    return map;
  }, [outline.items, localPositions]);

  const itemById = useMemo(() => {
    const m = new Map<string, FlowOutlineNodeItem>();
    for (const it of outline.items) m.set(it.id, it);
    return m;
  }, [outline.items]);

  const clientToWorld = useCallback(
    (clientX: number, clientY: number): [number, number] => {
      const rect = viewportRef.current?.getBoundingClientRect();
      if (!rect) return [0, 0];
      return [(clientX - rect.left - pan.x) / zoom, (clientY - rect.top - pan.y) / zoom];
    },
    [pan.x, pan.y, zoom],
  );

  const getSocketAnchor = useCallback(
    (nodeId: string, side: 'input' | 'output', portName: string): [number, number] | null => {
      const item = itemById.get(nodeId);
      const pos = resolvedPositions[nodeId];
      if (!item || !pos) return null;
      const list = side === 'input' ? (item.ports?.inputs ?? []) : (item.ports?.outputs ?? []);
      const idx = list.findIndex((p) => p.name === portName);
      const row = idx >= 0 ? idx : 0;
      const x = side === 'output' ? pos[0] + NODE_WIDTH : pos[0];
      const y = pos[1] + PORT_TOP_Y + row * PORT_ROW_H + PORT_ROW_H * 0.5;
      return [x, y];
    },
    [itemById, resolvedPositions],
  );

  const handleFitView = useCallback(() => {
    const rect = viewportRef.current?.getBoundingClientRect();
    const coords = Object.values(resolvedPositions);
    if (!rect || coords.length === 0) {
      setPan({ x: 28, y: 24 });
      setZoom(0.88);
      return;
    }
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    for (const [x, y] of coords) {
      minX = Math.min(minX, x);
      minY = Math.min(minY, y);
      maxX = Math.max(maxX, x + NODE_WIDTH);
      maxY = Math.max(maxY, y + 210);
    }
    for (const grp of outline.groups ?? []) {
      minX = Math.min(minX, grp.bounds[0]);
      minY = Math.min(minY, grp.bounds[1]);
      maxX = Math.max(maxX, grp.bounds[0] + grp.bounds[2]);
      maxY = Math.max(maxY, grp.bounds[1] + grp.bounds[3]);
    }
    const worldW = Math.max(360, maxX - minX + 96);
    const worldH = Math.max(260, maxY - minY + 96);
    const nextZoom = Math.max(0.32, Math.min(1.15, Math.min(rect.width / worldW, rect.height / worldH)));
    setZoom(Number(nextZoom.toFixed(3)));
    setPan({
      x: Math.round((rect.width - (maxX + minX) * nextZoom) * 0.5),
      y: Math.round((rect.height - (maxY + minY) * nextZoom) * 0.5),
    });
  }, [outline.groups, resolvedPositions]);

  // Global window pointer move/up handlers for smooth dragging outside card bounds
  useEffect(() => {
    if (!panning && !dragNode && !wireDraft) return;

    const handleMove = (e: PointerEvent) => {
      if (panning) {
        setPan({
          x: panning.origPanX + (e.clientX - panning.startClientX),
          y: panning.origPanY + (e.clientY - panning.startClientY),
        });
      } else if (dragNode) {
        const dx = e.clientX - dragNode.startClientX;
        const dy = e.clientY - dragNode.startClientY;
        const moved = dragNode.moved || Math.hypot(dx, dy) > 4;
        if (moved) {
          const nextX = Math.round((dragNode.origX + dx / zoom) / 8) * 8;
          const nextY = Math.round((dragNode.origY + dy / zoom) / 8) * 8;
          setDragNode((prev) => (prev ? { ...prev, moved: true } : null));
          setLocalPositions((prev) => ({ ...prev, [dragNode.nodeId]: [nextX, nextY] }));
        }
      } else if (wireDraft) {
        const [wx, wy] = clientToWorld(e.clientX, e.clientY);
        const moved =
          wireDraft.moved || Math.hypot(wx - wireDraft.anchorX, wy - wireDraft.anchorY) > 10;
        setWireDraft((prev) => (prev ? { ...prev, cursorX: wx, cursorY: wy, moved } : null));
      }
    };

    const handleUp = (e: PointerEvent) => {
      if (panning) {
        setPanning(null);
      }
      if (dragNode) {
        const finalPos = localPositions[dragNode.nodeId];
        if (dragNode.moved && finalPos) {
          onLayoutNodes({ [dragNode.nodeId]: finalPos });
        }
        setDragNode(null);
      }
      if (wireDraft && wireDraft.moved) {
        // Check if released over a socket button via data attributes
        const el = document.elementFromPoint(e.clientX, e.clientY)?.closest('[data-ff-port]');
        if (el instanceof HTMLElement) {
          const targetNode = el.dataset.ffNode ?? '';
          const targetPort = el.dataset.ffPort ?? '';
          const targetSide = el.dataset.ffSide as 'input' | 'output' | undefined;
          const targetType = el.dataset.ffType as PipelinePortType | undefined;
          if (targetNode && targetPort && targetNode !== wireDraft.nodeId && targetType) {
            if (
              wireDraft.direction === 'from-output' &&
              targetSide === 'input' &&
              arePipelinePortsCompatible(wireDraft.portType, targetType)
            ) {
              onConnectPorts(wireDraft.nodeId, wireDraft.portName, targetNode, targetPort);
              setWireDraft(null);
              return;
            }
            if (
              wireDraft.direction === 'from-input' &&
              targetSide === 'output' &&
              arePipelinePortsCompatible(targetType, wireDraft.portType)
            ) {
              onConnectPorts(targetNode, targetPort, wireDraft.nodeId, wireDraft.portName);
              setWireDraft(null);
              return;
            }
          }
        }
        // Released on empty canvas -> open compatible quick-create menu!
        const rect = viewportRef.current?.getBoundingClientRect();
        if (rect && e.clientX >= rect.left && e.clientX <= rect.right && e.clientY >= rect.top && e.clientY <= rect.bottom) {
          const [wx, wy] = clientToWorld(e.clientX, e.clientY);
          setQuickCreate({
            worldX: Math.round(wx / 8) * 8,
            worldY: Math.round(wy / 8) * 8,
            screenX: Math.min(rect.width - 250, Math.max(12, e.clientX - rect.left)),
            screenY: Math.min(rect.height - 220, Math.max(12, e.clientY - rect.top)),
            direction: wireDraft.direction,
            sourceNodeId: wireDraft.nodeId,
            sourcePortName: wireDraft.portName,
            sourcePortType: wireDraft.portType,
          });
        }
        setWireDraft(null);
      }
    };

    window.addEventListener('pointermove', handleMove);
    window.addEventListener('pointerup', handleUp);
    return () => {
      window.removeEventListener('pointermove', handleMove);
      window.removeEventListener('pointerup', handleUp);
    };
  }, [
    panning,
    dragNode,
    wireDraft,
    zoom,
    localPositions,
    clientToWorld,
    onLayoutNodes,
    onConnectPorts,
  ]);

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (e.ctrlKey || e.metaKey || Math.abs(e.deltaY) > 0) {
      e.preventDefault();
      const rect = viewportRef.current?.getBoundingClientRect();
      if (!rect) return;
      const factor = e.deltaY < 0 ? 1.09 : 0.92;
      const nextZoom = Math.max(0.28, Math.min(1.85, zoom * factor));
      const cursorX = e.clientX - rect.left;
      const cursorY = e.clientY - rect.top;
      const worldX = (cursorX - pan.x) / zoom;
      const worldY = (cursorY - pan.y) / zoom;
      setZoom(Number(nextZoom.toFixed(3)));
      setPan({
        x: cursorX - worldX * nextZoom,
        y: cursorY - worldY * nextZoom,
      });
    }
  };

  const handleSocketPointerDown = (
    e: React.PointerEvent,
    nodeId: string,
    side: 'input' | 'output',
    port: PipelinePortDescriptor,
  ) => {
    e.stopPropagation();
    setQuickCreate(null);

    // Support 2-click connection as well as drag-wire!
    if (wireDraft && !wireDraft.moved && wireDraft.nodeId !== nodeId) {
      if (
        wireDraft.direction === 'from-output' &&
        side === 'input' &&
        arePipelinePortsCompatible(wireDraft.portType, port.type)
      ) {
        onConnectPorts(wireDraft.nodeId, wireDraft.portName, nodeId, port.name);
        setWireDraft(null);
        return;
      }
      if (
        wireDraft.direction === 'from-input' &&
        side === 'output' &&
        arePipelinePortsCompatible(port.type, wireDraft.portType)
      ) {
        onConnectPorts(nodeId, port.name, wireDraft.nodeId, wireDraft.portName);
        setWireDraft(null);
        return;
      }
    }

    const anchor = getSocketAnchor(nodeId, side, port.name) ?? [0, 0];
    setWireDraft({
      direction: side === 'output' ? 'from-output' : 'from-input',
      nodeId,
      portName: port.name,
      portType: port.type,
      anchorX: anchor[0],
      anchorY: anchor[1],
      cursorX: anchor[0],
      cursorY: anchor[1],
      moved: false,
    });
  };

  const quickCreateMatches = useMemo(() => {
    if (!quickCreate) return [];
    return findCompatibleNodesForWireDrop(quickCreate.direction, quickCreate.sourcePortType);
  }, [quickCreate]);

  const legacySpineItems = useMemo(
    () => (outline.isGraph ? [] : outline.items.filter((it) => it.role === 'spine')),
    [outline.isGraph, outline.items],
  );

  return (
    <section className="flow-canvas-pane flow-ff-pane" aria-label="2D 全片自由创作流水线画布">
      <div className="flow-ff-hud-bar">
        <div className="flow-status-chips">
          <span className="flow-chip">
            {outline.isGraph
              ? '2D 无限自由流水线 · 拖拽端口连线 · 拖到空白处快速建节点'
              : '线性胶囊视图 · 添加任意生成/包装节点即可无缝升级为自由连线图'}
          </span>
          {wireDraft && !wireDraft.moved && (
            <span className="flow-chip unbaked">
              正在连线：{wireDraft.nodeId}.{wireDraft.portName} ({wireDraft.portType}) — 点击目标端口完成连接或按空白取消
            </span>
          )}
        </div>
        <div className="flow-ff-zoom-controls">
          <button
            type="button"
            className="secondary"
            title="缩小画布"
            onClick={() => setZoom((z) => Math.max(0.28, Number((z * 0.88).toFixed(2))))}
          >
            −
          </button>
          <button
            type="button"
            className="secondary"
            title="重置 100% 缩放"
            onClick={() => setZoom(1)}
          >
            {Math.round(zoom * 100)}%
          </button>
          <button
            type="button"
            className="secondary"
            title="放大画布"
            onClick={() => setZoom((z) => Math.min(1.85, Number((z * 1.14).toFixed(2))))}
          >
            +
          </button>
          <button type="button" className="secondary" onClick={handleFitView}>
            适配全图
          </button>
        </div>
      </div>

      <div
        ref={viewportRef}
        className="flow-ff-viewport"
        onWheel={handleWheel}
        onPointerDown={(e) => {
          if (e.target === e.currentTarget || (e.target as HTMLElement).classList.contains('flow-ff-world')) {
            setQuickCreate(null);
            setWireDraft(null);
            setPanning({
              startClientX: e.clientX,
              startClientY: e.clientY,
              origPanX: pan.x,
              origPanY: pan.y,
            });
          }
        }}
      >
        <div
          className="flow-ff-world"
          style={{
            transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
          }}
        >
          {/* 1. Region Group Frames (`① 本期可变输入区`, `② 风格锁死区`, `③ 生成与合成流水线`) */}
          {(outline.groups ?? []).map((grp) => (
            <div
              key={grp.id}
              className={`flow-ff-group ${grp.locked ? 'locked' : ''}`}
              style={{
                left: grp.bounds[0],
                top: grp.bounds[1],
                width: grp.bounds[2],
                height: grp.bounds[3],
                borderColor: grp.color ?? 'var(--vm-line-2)',
              }}
            >
              <div className="flow-ff-group-title" style={{ color: grp.color ?? 'var(--vm-text-2)' }}>
                {grp.locked && <Icon name="lock" size={12} />}
                <span>{grp.title}</span>
              </div>
            </div>
          ))}

          {/* 2. Interactive Bezier SVG Wire Layer */}
          <svg className="flow-ff-wires-svg" width={4000} height={3000}>
            {(outline.edges ?? []).map((edge) => {
              const srcAnchor = getSocketAnchor(edge.fromNode, 'output', edge.fromPort);
              const dstAnchor = getSocketAnchor(edge.toNode, 'input', edge.toPort);
              if (!srcAnchor || !dstAnchor) return null;
              const srcItem = itemById.get(edge.fromNode);
              const srcPortSpec = srcItem?.ports?.outputs.find((o) => o.name === edge.fromPort);
              const strokeVar = srcPortSpec
                ? pipelinePortColorVar(srcPortSpec.type)
                : 'var(--vm-text-3)';
              const d = computeWireBezierPath(
                srcAnchor[0],
                srcAnchor[1],
                dstAnchor[0],
                dstAnchor[1],
              );
              const isHighlighted =
                hoveredEdgeId === edge.id ||
                selectedNodeId === edge.fromNode ||
                selectedNodeId === edge.toNode;
              const midX = (srcAnchor[0] + dstAnchor[0]) * 0.5;
              const midY = (srcAnchor[1] + dstAnchor[1]) * 0.5;

              return (
                <g
                  key={edge.id}
                  className="flow-ff-wire-group"
                  onMouseEnter={() => setHoveredEdgeId(edge.id)}
                  onMouseLeave={() => setHoveredEdgeId((prev) => (prev === edge.id ? '' : prev))}
                >
                  <path
                    d={d}
                    className="flow-ff-wire-hit"
                    onClick={(ev) => {
                      ev.stopPropagation();
                      if (!busyMsg) onDisconnectEdge(edge);
                    }}
                  >
                    <title>点击断开连线：{edge.fromNode}.{edge.fromPort} → {edge.toNode}.{edge.toPort}</title>
                  </path>
                  <path
                    d={d}
                    className={`flow-ff-wire-path ${isHighlighted ? 'highlighted' : ''}`}
                    style={{ stroke: strokeVar }}
                  />
                  {hoveredEdgeId === edge.id && (
                    <g
                      className="flow-ff-wire-cut"
                      transform={`translate(${midX}, ${midY})`}
                      onClick={(ev) => {
                        ev.stopPropagation();
                        if (!busyMsg) onDisconnectEdge(edge);
                      }}
                    >
                      <circle r={9} />
                      <text textAnchor="middle" dominantBaseline="central">
                        ×
                      </text>
                    </g>
                  )}
                </g>
              );
            })}

            {/* Sequential dashed preview connectors for legacy spine flows */}
            {!outline.isGraph &&
              legacySpineItems.slice(0, -1).map((item, idx) => {
                const next = legacySpineItems[idx + 1];
                const p1 = resolvedPositions[item.id];
                const p2 = resolvedPositions[next.id];
                if (!p1 || !p2) return null;
                return (
                  <path
                    key={`spine-${item.id}-${next.id}`}
                    d={computeWireBezierPath(p1[0] + NODE_WIDTH, p1[1] + 56, p2[0], p2[1] + 56)}
                    className="flow-ff-wire-legacy"
                  />
                );
              })}

            {/* Live rubber-band Bezier wire while dragging or 2-click connecting */}
            {wireDraft && (
              <path
                d={
                  wireDraft.direction === 'from-output'
                    ? computeWireBezierPath(
                        wireDraft.anchorX,
                        wireDraft.anchorY,
                        wireDraft.cursorX,
                        wireDraft.cursorY,
                      )
                    : computeWireBezierPath(
                        wireDraft.cursorX,
                        wireDraft.cursorY,
                        wireDraft.anchorX,
                        wireDraft.anchorY,
                      )
                }
                className="flow-ff-wire-draft"
                style={{ stroke: pipelinePortColorVar(wireDraft.portType) }}
              />
            )}
          </svg>

          {/* 3. Freeform 2D Pipeline Node Cards */}
          {outline.items.map((item) => {
            const pos = resolvedPositions[item.id] ?? [100, 100];
            const isSelected = selectedNodeId === item.id;
            const isAtPlayhead = playheadNodeId === item.id;
            const inputs = item.ports?.inputs ?? [];
            const outputs = item.ports?.outputs ?? [];
            const accentVar = pipelineCategoryColorVar(item.ports?.category);

            const bake = item.bakeSummary;
            const batchItems = bake?.items ?? [];
            const activeItemId = activeItemByNode[item.id] ?? batchItems[0]?.itemId ?? '';
            const activeIdx = Math.max(
              0,
              batchItems.findIndex((bi) => bi.itemId === activeItemId),
            );
            const currentBatchItem = batchItems[activeIdx];

            return (
              <div
                key={item.id}
                className={[
                  'flow-ff-node',
                  isSelected ? 'selected' : '',
                  isAtPlayhead ? 'at-playhead' : '',
                  item.locked ? 'locked' : '',
                  !item.enabled ? 'disabled' : '',
                ]
                  .filter(Boolean)
                  .join(' ')}
                style={{
                  left: pos[0],
                  top: pos[1],
                  width: NODE_WIDTH,
                }}
                onClick={(e) => {
                  e.stopPropagation();
                  onSelectNode(item.id);
                }}
              >
                {/* Header bar (draggable handle) */}
                <div
                  className="flow-ff-header"
                  style={{ borderTopColor: accentVar }}
                  onPointerDown={(e) => {
                    if ((e.target as HTMLElement).closest('button')) return;
                    e.stopPropagation();
                    onSelectNode(item.id);
                    setQuickCreate(null);
                    setDragNode({
                      nodeId: item.id,
                      startClientX: e.clientX,
                      startClientY: e.clientY,
                      origX: pos[0],
                      origY: pos[1],
                      moved: false,
                    });
                  }}
                >
                  <span className="flow-ff-badge" style={{ color: accentVar }}>
                    {item.ports?.badge ?? item.type}
                  </span>
                  <strong className="flow-ff-title" title={item.name}>
                    {item.name}
                  </strong>
                  <button
                    type="button"
                    className={`flow-ff-lock-btn ${item.locked ? 'is-locked' : ''}`}
                    title={item.locked ? '已跨期锁定（点击解锁）' : '点击锁定为跨期复用节点'}
                    onClick={(e) => {
                      e.stopPropagation();
                      onToggleLock(item.id, !item.locked);
                    }}
                  >
                    <Icon name={item.locked ? 'lock' : 'unlock'} size={12} />
                  </button>
                </div>

                {/* Input & Output Semantic Sockets (exact 24px row geometry) */}
                {(inputs.length > 0 || outputs.length > 0) && (
                  <div className="flow-ff-ports-grid">
                    <div className="flow-ff-ports-col in">
                      {inputs.map((inp) => {
                        const connected = (outline.edges ?? []).some(
                          (ed) => ed.toNode === item.id && ed.toPort === inp.name,
                        );
                        return (
                          <button
                            key={inp.name}
                            type="button"
                            className={`flow-ff-socket-row in ${connected ? 'connected' : ''}`}
                            data-ff-node={item.id}
                            data-ff-port={inp.name}
                            data-ff-side="input"
                            data-ff-type={inp.type}
                            title={`${inp.label} (${inp.type})`}
                            onPointerDown={(e) => handleSocketPointerDown(e, item.id, 'input', inp)}
                          >
                            <span
                              className="flow-ff-socket-dot"
                              style={{ background: pipelinePortColorVar(inp.type) }}
                            />
                            <span className="flow-ff-socket-label">{inp.label}</span>
                          </button>
                        );
                      })}
                    </div>
                    <div className="flow-ff-ports-col out">
                      {outputs.map((out) => {
                        const connected = (outline.edges ?? []).some(
                          (ed) => ed.fromNode === item.id && ed.fromPort === out.name,
                        );
                        return (
                          <button
                            key={out.name}
                            type="button"
                            className={`flow-ff-socket-row out ${connected ? 'connected' : ''}`}
                            data-ff-node={item.id}
                            data-ff-port={out.name}
                            data-ff-side="output"
                            data-ff-type={out.type}
                            title={`${out.label} (${out.type}) — 拖出连线`}
                            onPointerDown={(e) => handleSocketPointerDown(e, item.id, 'output', out)}
                          >
                            <span className="flow-ff-socket-label">{out.label}</span>
                            <span
                              className="flow-ff-socket-dot"
                              style={{ background: pipelinePortColorVar(out.type) }}
                            />
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}

                {/* Node Summary & Batch `< 1 / N >` Pager for Generative Nodes */}
                <div className="flow-ff-body">
                  {bake ? (
                    <div className="flow-ff-batch-box">
                      <div className="flow-ff-batch-head">
                        <span className="flow-ff-backend-tag">{bake.backend}</span>
                        <span
                          className={`flow-ff-bake-count ${bake.bakedCount === bake.totalItems && bake.totalItems > 0 ? 'done' : 'pending'}`}
                        >
                          已烘焙 {bake.bakedCount}/{bake.totalItems}
                        </span>
                      </div>

                      {batchItems.length > 0 && currentBatchItem && (
                        <>
                          <div className="flow-ff-pager">
                            <button
                              type="button"
                              disabled={batchItems.length <= 1}
                              onClick={(e) => {
                                e.stopPropagation();
                                const prevIdx =
                                  (activeIdx - 1 + batchItems.length) % batchItems.length;
                                onChangeActiveItem(item.id, batchItems[prevIdx].itemId);
                              }}
                            >
                              ‹
                            </button>
                            <span>
                              {activeIdx + 1} / {batchItems.length} · {currentBatchItem.label}
                            </span>
                            <button
                              type="button"
                              disabled={batchItems.length <= 1}
                              onClick={(e) => {
                                e.stopPropagation();
                                const nextIdx = (activeIdx + 1) % batchItems.length;
                                onChangeActiveItem(item.id, batchItems[nextIdx].itemId);
                              }}
                            >
                              ›
                            </button>
                          </div>
                          <p className="flow-ff-prompt-preview" title={currentBatchItem.composedPrompt}>
                            {currentBatchItem.composedPrompt || '（暂无提示词/台词）'}
                          </p>
                        </>
                      )}

                      <div className="flow-ff-card-actions">
                        <button
                          type="button"
                          className="secondary"
                          onClick={(e) => {
                            e.stopPropagation();
                            onSelectNode(item.id);
                            onOpenRecipeMapper(item.id, bake.workflow, currentBatchItem?.itemId);
                          }}
                        >
                          ⚙ 配方槽位
                        </button>
                        <button
                          type="button"
                          className="primary"
                          disabled={Boolean(busyMsg)}
                          onClick={(e) => {
                            e.stopPropagation();
                            onRunSingleItem(item.id, currentBatchItem?.itemId);
                          }}
                        >
                          {currentBatchItem?.isBaked ? '↻ 重抽此镜' : '▶ 生成此镜'}
                        </button>
                      </div>
                    </div>
                  ) : (
                    <small className="flow-ff-summary">{item.summary}</small>
                  )}

                  {/* Footer badges (duration, playhead, legacy controls) */}
                  <div className="flow-ff-foot">
                    <code>{item.id}</code>
                    {isAtPlayhead && <span className="flow-playhead-pill">▶ 播放头</span>}
                    {typeof item.startSeconds === 'number' && typeof item.endSeconds === 'number' && (
                      <span>
                        {item.startSeconds.toFixed(1)}s–{item.endSeconds.toFixed(1)}s
                      </span>
                    )}
                  </div>

                  {!outline.isGraph && item.role === 'spine' && (
                    <div className="flow-card-move" onClick={(e) => e.stopPropagation()}>
                      <button
                        type="button"
                        className="secondary"
                        disabled={Boolean(busyMsg)}
                        onClick={() => onMoveLegacySpine(item.id, -1)}
                      >
                        ◀ 前移
                      </button>
                      <button
                        type="button"
                        className="secondary"
                        disabled={Boolean(busyMsg)}
                        onClick={() => onMoveLegacySpine(item.id, 1)}
                      >
                        后移 ▶
                      </button>
                    </div>
                  )}
                  {item.role === 'draft' && (
                    <div className="flow-card-move" onClick={(e) => e.stopPropagation()}>
                      <button
                        type="button"
                        className="secondary"
                        disabled={Boolean(busyMsg)}
                        onClick={() => onRestoreLegacyDraft(item)}
                      >
                        接入管线
                      </button>
                    </div>
                  )}
                </div>
              </div>
            );
          })}
        </div>

        {/* 4. Drag-Wire-to-Empty-Space Contextual Quick-Create Menu */}
        {quickCreate && (
          <div
            className="flow-ff-quick-menu"
            style={{ left: quickCreate.screenX, top: quickCreate.screenY }}
            onPointerDown={(e) => e.stopPropagation()}
          >
            <div className="flow-ff-quick-head">
              <strong>新建兼容节点并自动连线 ({quickCreate.sourcePortType})</strong>
              <button type="button" onClick={() => setQuickCreate(null)}>
                ×
              </button>
            </div>
            {quickCreateMatches.length === 0 ? (
              <p className="flow-hint">无匹配此端口类型的节点。</p>
            ) : (
              <div className="flow-ff-quick-list">
                {quickCreateMatches.map(({ entry, targetPort }) => (
                  <button
                    key={`${entry.type}-${targetPort.name}`}
                    type="button"
                    className="flow-add-item"
                    onClick={() => {
                      const q = quickCreate;
                      setQuickCreate(null);
                      onQuickCreateConnectedNode({
                        kind: entry.type,
                        pos: [q.worldX, q.worldY],
                        direction: q.direction,
                        existingNodeId: q.sourceNodeId,
                        existingPort: q.sourcePortName,
                        newNodePort: targetPort.name,
                      });
                    }}
                  >
                    <strong>
                      {entry.label} <small>→ {targetPort.label}</small>
                    </strong>
                    <small>{entry.shortHint}</small>
                  </button>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </section>
  );
}
