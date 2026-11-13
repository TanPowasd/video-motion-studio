import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { Asset } from '../../core/model.js';
import {
  arePinsCompatible,
  resolveBlueprintNodePins,
  type BlueprintComment,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintLink,
  type BlueprintNode,
  type BlueprintPinSpec,
  type BlueprintPinType,
} from '../../core/blueprint/index.js';
import { BlueprintContextMenu } from './BlueprintContextMenu.js';
import { BlueprintNodeCard } from './BlueprintNodeCard.js';
import {
  bezierWirePath,
  commentToneVar,
  fallbackPinWorldPos,
  pinColorVar,
  type BlueprintPaletteAction,
  type ContextMenuState,
  type DragPinState,
} from './ui-model.js';

export interface BlueprintCanvasProps {
  doc: BlueprintDocument;
  activeGraph: BlueprintGraph;
  resolveExternal: (path: string) => BlueprintDocument | undefined;
  snapshotFiles: Record<string, string>;
  assets: Asset[];
  selectedNodeIds: string[];
  selectedCommentId?: string;
  executedNodeIds: Set<string>;
  cachedNodeIds: Set<string>;
  fitTrigger: number;
  onSelectNodes: (ids: string[], commentId?: string) => void;
  onMutateGraph: (mutator: (graph: BlueprintGraph) => BlueprintGraph) => void;
  onOpenMacro: (macroGraphId: string) => void;
  onAddCommentForSelection: () => void;
}

interface MarqueeBox {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

export function BlueprintCanvas({
  doc,
  activeGraph,
  resolveExternal,
  snapshotFiles,
  assets,
  selectedNodeIds,
  selectedCommentId,
  executedNodeIds,
  cachedNodeIds,
  fitTrigger,
  onSelectNodes,
  onMutateGraph,
  onOpenMacro,
  onAddCommentForSelection,
}: BlueprintCanvasProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [camera, setCamera] = useState({ panX: 60, panY: 50, zoom: 0.92 });
  const [livePositions, setLivePositions] = useState<Record<string, { x: number; y: number }>>({});
  const [liveCommentPos, setLiveCommentPos] = useState<Record<string, { x: number; y: number }>>({});
  const [dragPin, setDragPin] = useState<DragPinState | null>(null);
  const [marquee, setMarquee] = useState<MarqueeBox | null>(null);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
  const [pinAnchors, setPinAnchors] = useState<Record<string, { x: number; y: number }>>({});

  const gestureRef = useRef<
    | {
        kind: 'pan';
        button: number;
        startClientX: number;
        startClientY: number;
        basePanX: number;
        basePanY: number;
        moved: boolean;
      }
    | {
        kind: 'nodes';
        startClientX: number;
        startClientY: number;
        nodeStarts: Array<{ id: string; x: number; y: number }>;
        moved: boolean;
      }
    | {
        kind: 'comment';
        commentId: string;
        startClientX: number;
        startClientY: number;
        commentStart: { x: number; y: number };
        enclosedNodes: Array<{ id: string; x: number; y: number }>;
        moved: boolean;
      }
    | {
        kind: 'marquee';
        startWorldX: number;
        startWorldY: number;
        additive: boolean;
      }
    | null
  >(null);

  const screenToWorld = useCallback(
    (clientX: number, clientY: number) => {
      const rect = containerRef.current?.getBoundingClientRect();
      const left = rect?.left ?? 0;
      const top = rect?.top ?? 0;
      return {
        x: (clientX - left - camera.panX) / camera.zoom,
        y: (clientY - top - camera.panY) / camera.zoom,
      };
    },
    [camera],
  );

  // Fit graph in viewport when requested or switching graphs
  useEffect(() => {
    const el = containerRef.current;
    if (!el || activeGraph.nodes.length === 0) return;
    const rect = el.getBoundingClientRect();
    if (rect.width < 100 || rect.height < 100) return;
    let minX = Infinity,
      minY = Infinity,
      maxX = -Infinity,
      maxY = -Infinity;
    for (const n of activeGraph.nodes) {
      minX = Math.min(minX, n.x - 20);
      minY = Math.min(minY, n.y - 20);
      maxX = Math.max(maxX, n.x + 290);
      maxY = Math.max(maxY, n.y + 230);
    }
    for (const c of activeGraph.comments) {
      minX = Math.min(minX, c.x);
      minY = Math.min(minY, c.y);
      maxX = Math.max(maxX, c.x + c.width);
      maxY = Math.max(maxY, c.y + c.height);
    }
    const contentW = Math.max(320, maxX - minX);
    const contentH = Math.max(240, maxY - minY);
    const zoom = Math.max(
      0.42,
      Math.min(1.05, Math.min((rect.width - 96) / contentW, (rect.height - 96) / contentH)),
    );
    const panX = Math.round((rect.width - contentW * zoom) / 2 - minX * zoom);
    const panY = Math.round((rect.height - contentH * zoom) / 2 - minY * zoom);
    setCamera({ panX, panY, zoom });
  }, [activeGraph.id, fitTrigger]);

  // Measure real DOM pin centers in world space so wires connect cleanly to exact pin glyphs
  const displayedNodes = useMemo(
    () =>
      activeGraph.nodes.map((n) =>
        livePositions[n.id] ? { ...n, x: livePositions[n.id].x, y: livePositions[n.id].y } : n,
      ),
    [activeGraph.nodes, livePositions],
  );

  const displayedComments = useMemo(
    () =>
      activeGraph.comments.map((c) =>
        liveCommentPos[c.id] ? { ...c, x: liveCommentPos[c.id].x, y: liveCommentPos[c.id].y } : c,
      ),
    [activeGraph.comments, liveCommentPos],
  );

  useLayoutEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const canvasRect = el.getBoundingClientRect();
    if (canvasRect.width === 0) return;
    const next: Record<string, { x: number; y: number }> = {};
    const buttons = el.querySelectorAll<HTMLElement>('[data-pin-node]');
    buttons.forEach((btn) => {
      const nodeId = btn.dataset.pinNode;
      const dir = btn.dataset.pinDir;
      const name = btn.dataset.pinName;
      if (!nodeId || !dir || !name) return;
      const r = btn.getBoundingClientRect();
      next[`${nodeId}:${dir}:${name}`] = {
        x: (r.left + r.width / 2 - canvasRect.left - camera.panX) / camera.zoom,
        y: (r.top + r.height / 2 - canvasRect.top - camera.panY) / camera.zoom,
      };
    });
    setPinAnchors(next);
  }, [displayedNodes, activeGraph.links, doc.variables, camera.zoom]);

  const getPinPos = useCallback(
    (node: BlueprintNode, dir: 'in' | 'out', pinName: string) => {
      return (
        pinAnchors[`${node.id}:${dir}:${pinName}`] ??
        fallbackPinWorldPos(node, doc, dir, pinName, resolveExternal, activeGraph)
      );
    },
    [pinAnchors, doc, resolveExternal, activeGraph],
  );

  // Connected pin sets per node + output pin type map
  const { inConnectedByNode, outConnectedByNode, outPinTypeMap } = useMemo(() => {
    const inMap = new Map<string, Set<string>>();
    const outMap = new Map<string, Set<string>>();
    const typeMap = new Map<string, BlueprintPinType>();

    for (const n of displayedNodes) {
      const resolved = resolveBlueprintNodePins(n, doc, activeGraph, resolveExternal);
      for (const op of resolved.outputs) {
        typeMap.set(`${n.id}:${op.name}`, op.type);
      }
    }
    for (const l of activeGraph.links) {
      if (!outMap.has(l.fromNodeId)) outMap.set(l.fromNodeId, new Set());
      outMap.get(l.fromNodeId)!.add(l.fromPin);
      if (!inMap.has(l.toNodeId)) inMap.set(l.toNodeId, new Set());
      inMap.get(l.toNodeId)!.add(l.toPin);
    }
    return { inConnectedByNode: inMap, outConnectedByNode: outMap, outPinTypeMap: typeMap };
  }, [displayedNodes, activeGraph, doc, resolveExternal]);

  // Compatible target pins during live pin drag
  const compatibleByNode = useMemo(() => {
    const map = new Map<string, Set<string>>();
    if (!dragPin) return map;
    for (const n of displayedNodes) {
      if (n.id === dragPin.nodeId) continue;
      const resolved = resolveBlueprintNodePins(n, doc, activeGraph, resolveExternal);
      const set = new Set<string>();
      if (dragPin.direction === 'out') {
        for (const ip of resolved.inputs) {
          if (
            arePinsCompatible(
              { type: dragPin.pinType, isArray: dragPin.isArray },
              { type: ip.type, isArray: ip.isArray },
            )
          ) {
            set.add(`in:${ip.name}`);
          }
        }
      } else {
        for (const op of resolved.outputs) {
          if (
            arePinsCompatible(
              { type: op.type, isArray: op.isArray },
              { type: dragPin.pinType, isArray: dragPin.isArray },
            )
          ) {
            set.add(`out:${op.name}`);
          }
        }
      }
      if (set.size > 0) map.set(n.id, set);
    }
    return map;
  }, [dragPin, displayedNodes, doc, activeGraph, resolveExternal]);

  const connectPins = useCallback(
    (
      fromNodeId: string,
      fromPin: string,
      fromType: BlueprintPinType,
      toNodeId: string,
      toPin: string,
    ) => {
      if (fromNodeId === toNodeId) return;
      onMutateGraph((g) => {
        // UE rule: an exec output pin has 1 outgoing wire; a non-exec data input pin has 1 incoming wire
        const filtered = g.links.filter((l) => {
          if (l.fromNodeId === fromNodeId && l.fromPin === fromPin && l.toNodeId === toNodeId && l.toPin === toPin) {
            return false;
          }
          if (fromType === 'exec' && l.fromNodeId === fromNodeId && l.fromPin === fromPin) {
            return false;
          }
          if (fromType !== 'exec' && l.toNodeId === toNodeId && l.toPin === toPin) {
            return false;
          }
          return true;
        });
        const newLink: BlueprintLink = {
          id: `lnk-${crypto.randomUUID().slice(0, 8)}`,
          fromNodeId,
          fromPin,
          toNodeId,
          toPin,
        };
        return { ...g, links: [...filtered, newLink] };
      });
    },
    [onMutateGraph],
  );

  // Canvas keyboard shortcuts (Delete, C for Comment Box)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest('input,textarea,select,[contenteditable="true"]')) return;
      if (contextMenu) return;

      if ((e.key === 'Delete' || e.key === 'Backspace') && (selectedNodeIds.length > 0 || selectedCommentId)) {
        e.preventDefault();
        onMutateGraph((g) => {
          const protectedIds = new Set(
            g.nodes
              .filter((n) => n.type === 'macro.entry' || n.type === 'event.buildFilm' || n.type === 'event.construct')
              .map((n) => n.id),
          );
          const toDelete = new Set(selectedNodeIds.filter((id) => !protectedIds.has(id)));
          return {
            ...g,
            nodes: g.nodes.filter((n) => !toDelete.has(n.id)),
            links: g.links.filter((l) => !toDelete.has(l.fromNodeId) && !toDelete.has(l.toNodeId)),
            comments: selectedCommentId ? g.comments.filter((c) => c.id !== selectedCommentId) : g.comments,
          };
        });
        onSelectNodes([], undefined);
      } else if (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.toLowerCase() === 'c') {
        e.preventDefault();
        onAddCommentForSelection();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [selectedNodeIds, selectedCommentId, contextMenu, onMutateGraph, onSelectNodes, onAddCommentForSelection]);

  // Global pointer tracking for active canvas gestures
  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      if (dragPin) {
        const w = screenToWorld(e.clientX, e.clientY);
        setDragPin((prev) => (prev ? { ...prev, currentWorldX: w.x, currentWorldY: w.y } : null));
        return;
      }
      const g = gestureRef.current;
      if (!g) return;

      if (g.kind === 'pan') {
        const dx = e.clientX - g.startClientX;
        const dy = e.clientY - g.startClientY;
        if (Math.hypot(dx, dy) > 4) g.moved = true;
        if (g.moved) {
          setCamera((c) => ({ ...c, panX: g.basePanX + dx, panY: g.basePanY + dy }));
        }
      } else if (g.kind === 'nodes') {
        const dx = (e.clientX - g.startClientX) / camera.zoom;
        const dy = (e.clientY - g.startClientY) / camera.zoom;
        if (Math.hypot(dx, dy) > 2) g.moved = true;
        if (g.moved) {
          const next: Record<string, { x: number; y: number }> = {};
          for (const item of g.nodeStarts) {
            next[item.id] = {
              x: Math.round((item.x + dx) / 8) * 8,
              y: Math.round((item.y + dy) / 8) * 8,
            };
          }
          setLivePositions(next);
        }
      } else if (g.kind === 'comment') {
        const dx = (e.clientX - g.startClientX) / camera.zoom;
        const dy = (e.clientY - g.startClientY) / camera.zoom;
        if (Math.hypot(dx, dy) > 2) g.moved = true;
        if (g.moved) {
          const snapDx = Math.round(dx / 8) * 8;
          const snapDy = Math.round(dy / 8) * 8;
          setLiveCommentPos({
            [g.commentId]: { x: g.commentStart.x + snapDx, y: g.commentStart.y + snapDy },
          });
          const nextNodes: Record<string, { x: number; y: number }> = {};
          for (const n of g.enclosedNodes) {
            nextNodes[n.id] = { x: n.x + snapDx, y: n.y + snapDy };
          }
          setLivePositions(nextNodes);
        }
      } else if (g.kind === 'marquee') {
        const w = screenToWorld(e.clientX, e.clientY);
        setMarquee({
          x0: Math.min(g.startWorldX, w.x),
          y0: Math.min(g.startWorldY, w.y),
          x1: Math.max(g.startWorldX, w.x),
          y1: Math.max(g.startWorldY, w.y),
        });
      }
    };

    const onUp = (e: PointerEvent) => {
      if (dragPin) {
        // Check if released over empty space (pin button pointerUp handles direct pin-to-pin drop)
        const hitPin = (e.target as HTMLElement | null)?.closest?.('[data-pin-node]');
        if (!hitPin) {
          const w = screenToWorld(e.clientX, e.clientY);
          setContextMenu({
            screenX: e.clientX,
            screenY: e.clientY,
            worldX: w.x,
            worldY: w.y,
            fromPin: {
              nodeId: dragPin.nodeId,
              pinName: dragPin.pinName,
              direction: dragPin.direction,
              pinType: dragPin.pinType,
              isArray: dragPin.isArray,
            },
          });
        }
        setDragPin(null);
        return;
      }

      const g = gestureRef.current;
      gestureRef.current = null;
      if (!g) return;

      if (g.kind === 'pan' && g.button === 2 && !g.moved) {
        const w = screenToWorld(e.clientX, e.clientY);
        setContextMenu({
          screenX: e.clientX,
          screenY: e.clientY,
          worldX: w.x,
          worldY: w.y,
        });
      } else if (g.kind === 'nodes' && g.moved) {
        const latest = livePositions;
        setLivePositions({});
        onMutateGraph((gr) => ({
          ...gr,
          nodes: gr.nodes.map((n) => (latest[n.id] ? { ...n, x: latest[n.id].x, y: latest[n.id].y } : n)),
        }));
      } else if (g.kind === 'comment' && g.moved) {
        const latestC = liveCommentPos;
        const latestN = livePositions;
        setLiveCommentPos({});
        setLivePositions({});
        onMutateGraph((gr) => ({
          ...gr,
          comments: gr.comments.map((c) =>
            latestC[c.id] ? { ...c, x: latestC[c.id].x, y: latestC[c.id].y } : c,
          ),
          nodes: gr.nodes.map((n) => (latestN[n.id] ? { ...n, x: latestN[n.id].x, y: latestN[n.id].y } : n)),
        }));
      } else if (g.kind === 'marquee') {
        if (marquee && (marquee.x1 - marquee.x0 > 6 || marquee.y1 - marquee.y0 > 6)) {
          const hits = activeGraph.nodes
            .filter(
              (n) =>
                n.x + 220 >= marquee.x0 &&
                n.x <= marquee.x1 &&
                n.y + 90 >= marquee.y0 &&
                n.y <= marquee.y1,
            )
            .map((n) => n.id);
          onSelectNodes(
            g.additive ? [...new Set([...selectedNodeIds, ...hits])] : hits,
            undefined,
          );
        } else if (!g.additive) {
          onSelectNodes([], undefined);
        }
        setMarquee(null);
      }
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    return () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };
  }, [
    dragPin,
    camera.zoom,
    livePositions,
    liveCommentPos,
    marquee,
    activeGraph.nodes,
    selectedNodeIds,
    screenToWorld,
    onMutateGraph,
    onSelectNodes,
  ]);

  const handleNodePointerDown = useCallback(
    (e: React.PointerEvent, node: BlueprintNode) => {
      if (e.button !== 0) return;
      e.stopPropagation();
      setContextMenu(null);
      const additive = e.ctrlKey || e.metaKey || e.shiftKey;
      let nextSel = selectedNodeIds;
      if (additive) {
        nextSel = selectedNodeIds.includes(node.id)
          ? selectedNodeIds.filter((id) => id !== node.id)
          : [...selectedNodeIds, node.id];
        onSelectNodes(nextSel, undefined);
      } else if (!selectedNodeIds.includes(node.id)) {
        nextSel = [node.id];
        onSelectNodes(nextSel, undefined);
      }
      const movingIds = nextSel.includes(node.id) ? nextSel : [node.id];
      gestureRef.current = {
        kind: 'nodes',
        startClientX: e.clientX,
        startClientY: e.clientY,
        nodeStarts: activeGraph.nodes
          .filter((n) => movingIds.includes(n.id))
          .map((n) => ({ id: n.id, x: n.x, y: n.y })),
        moved: false,
      };
    },
    [selectedNodeIds, activeGraph.nodes, onSelectNodes],
  );

  const handlePinPointerDown = useCallback(
    (
      e: React.PointerEvent,
      node: BlueprintNode,
      pin: BlueprintPinSpec,
      direction: 'in' | 'out',
    ) => {
      e.stopPropagation();
      e.preventDefault();
      setContextMenu(null);

      // Alt+Click disconnects all wires on this pin (classic UE Blueprint shortcut!)
      if (e.altKey) {
        onMutateGraph((g) => ({
          ...g,
          links: g.links.filter((l) =>
            direction === 'in'
              ? !(l.toNodeId === node.id && l.toPin === pin.name)
              : !(l.fromNodeId === node.id && l.fromPin === pin.name),
          ),
        }));
        return;
      }

      const startPos = getPinPos(node, direction, pin.name);
      const curWorld = screenToWorld(e.clientX, e.clientY);
      setDragPin({
        nodeId: node.id,
        pinName: pin.name,
        direction,
        pinType: pin.type,
        isArray: pin.isArray,
        startWorldX: startPos.x,
        startWorldY: startPos.y,
        currentWorldX: curWorld.x,
        currentWorldY: curWorld.y,
      });
    },
    [getPinPos, screenToWorld, onMutateGraph],
  );

  const handlePinPointerUp = useCallback(
    (
      e: React.PointerEvent,
      node: BlueprintNode,
      pin: BlueprintPinSpec,
      direction: 'in' | 'out',
    ) => {
      if (!dragPin) return;
      e.stopPropagation();
      if (dragPin.nodeId === node.id || dragPin.direction === direction) {
        setDragPin(null);
        return;
      }
      const outSide =
        dragPin.direction === 'out'
          ? { nodeId: dragPin.nodeId, pinName: dragPin.pinName, type: dragPin.pinType, isArray: dragPin.isArray }
          : { nodeId: node.id, pinName: pin.name, type: pin.type, isArray: pin.isArray };
      const inSide =
        dragPin.direction === 'in'
          ? { nodeId: dragPin.nodeId, pinName: dragPin.pinName, type: dragPin.pinType, isArray: dragPin.isArray }
          : { nodeId: node.id, pinName: pin.name, type: pin.type, isArray: pin.isArray };

      if (
        arePinsCompatible(
          { type: outSide.type, isArray: outSide.isArray },
          { type: inSide.type, isArray: inSide.isArray },
        )
      ) {
        connectPins(outSide.nodeId, outSide.pinName, outSide.type, inSide.nodeId, inSide.pinName);
      }
      setDragPin(null);
    },
    [dragPin, connectPins],
  );

  const handleContextAction = useCallback(
    (action: BlueprintPaletteAction) => {
      if (!contextMenu) return;
      const newNodeId = `nd-${crypto.randomUUID().slice(0, 8)}`;
      const createdNode = action.createNode(newNodeId, contextMenu.worldX, contextMenu.worldY - 18);
      const fromPin = contextMenu.fromPin;
      setContextMenu(null);

      onMutateGraph((g) => {
        let nextLinks = [...g.links];
        if (fromPin && action.autoConnectPin) {
          const fromNodeId = fromPin.direction === 'out' ? fromPin.nodeId : newNodeId;
          const outPinName = fromPin.direction === 'out' ? fromPin.pinName : action.autoConnectPin;
          const toNodeId = fromPin.direction === 'out' ? newNodeId : fromPin.nodeId;
          const inPinName = fromPin.direction === 'out' ? action.autoConnectPin : fromPin.pinName;
          const wireType = fromPin.pinType;

          nextLinks = nextLinks.filter((l) => {
            if (wireType === 'exec' && l.fromNodeId === fromNodeId && l.fromPin === outPinName) return false;
            if (wireType !== 'exec' && l.toNodeId === toNodeId && l.toPin === inPinName) return false;
            return true;
          });
          nextLinks.push({
            id: `lnk-${crypto.randomUUID().slice(0, 8)}`,
            fromNodeId,
            fromPin: outPinName,
            toNodeId,
            toPin: inPinName,
          });
        }
        return {
          ...g,
          nodes: [...g.nodes, createdNode],
          links: nextLinks,
        };
      });
      onSelectNodes([newNodeId], undefined);
    },
    [contextMenu, onMutateGraph, onSelectNodes],
  );

  const nodeMap = useMemo(() => new Map(displayedNodes.map((n) => [n.id, n])), [displayedNodes]);

  // Minimap bounds
  const minimapData = useMemo(() => {
    if (displayedNodes.length === 0) return null;
    let minX = -100,
      minY = -100,
      maxX = 900,
      maxY = 600;
    for (const n of displayedNodes) {
      minX = Math.min(minX, n.x - 60);
      minY = Math.min(minY, n.y - 60);
      maxX = Math.max(maxX, n.x + 300);
      maxY = Math.max(maxY, n.y + 220);
    }
    const spanX = Math.max(600, maxX - minX);
    const spanY = Math.max(380, maxY - minY);
    return { minX, minY, spanX, spanY };
  }, [displayedNodes]);

  const minorStep = 20 * camera.zoom;
  const majorStep = 100 * camera.zoom;
  const bgPos = `${camera.panX}px ${camera.panY}px`;

  return (
    <div
      ref={containerRef}
      className="bp-canvas"
      style={{
        backgroundSize: `${minorStep}px ${minorStep}px, ${minorStep}px ${minorStep}px, ${majorStep}px ${majorStep}px, ${majorStep}px ${majorStep}px`,
        backgroundPosition: `${bgPos}, ${bgPos}, ${bgPos}, ${bgPos}`,
      }}
      onContextMenu={(e) => e.preventDefault()}
      onWheel={(e) => {
        e.preventDefault();
        const rect = containerRef.current?.getBoundingClientRect();
        if (!rect) return;
        const factor = e.deltaY < 0 ? 1.1 : 1 / 1.1;
        const nextZoom = Math.max(0.28, Math.min(1.85, camera.zoom * factor));
        const mx = e.clientX - rect.left;
        const my = e.clientY - rect.top;
        const wx = (mx - camera.panX) / camera.zoom;
        const wy = (my - camera.panY) / camera.zoom;
        setCamera({
          zoom: nextZoom,
          panX: mx - wx * nextZoom,
          panY: my - wy * nextZoom,
        });
      }}
      onPointerDown={(e) => {
        if (e.target !== containerRef.current && !(e.target as HTMLElement).classList.contains('bp-world-plane')) {
          return;
        }
        setContextMenu(null);
        // Right button or Middle button or Alt+Left -> UE5 Pan (Right-click without drag opens menu!)
        if (e.button === 2 || e.button === 1 || (e.button === 0 && e.altKey)) {
          gestureRef.current = {
            kind: 'pan',
            button: e.button,
            startClientX: e.clientX,
            startClientY: e.clientY,
            basePanX: camera.panX,
            basePanY: camera.panY,
            moved: false,
          };
          return;
        }
        if (e.button === 0) {
          const w = screenToWorld(e.clientX, e.clientY);
          gestureRef.current = {
            kind: 'marquee',
            startWorldX: w.x,
            startWorldY: w.y,
            additive: e.ctrlKey || e.metaKey || e.shiftKey,
          };
        }
      }}
    >
      {/* Infinite World Transform Plane */}
      <div
        className="bp-world-plane"
        style={{
          transform: `translate(${camera.panX}px, ${camera.panY}px) scale(${camera.zoom})`,
        }}
      >
        {/* Comment Boxes Layer (behind wires & nodes) */}
        {displayedComments.map((cmt: BlueprintComment) => {
          const isSel = selectedCommentId === cmt.id;
          return (
            <div
              key={cmt.id}
              className={`bp-comment-box ${isSel ? 'selected' : ''}`}
              style={{
                transform: `translate(${cmt.x}px, ${cmt.y}px)`,
                width: `${cmt.width}px`,
                height: `${cmt.height}px`,
                '--bp-cmt-color': commentToneVar(cmt.tone),
              } as React.CSSProperties}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                e.stopPropagation();
                onSelectNodes([], cmt.id);
                const enclosed = activeGraph.nodes
                  .filter(
                    (n) =>
                      n.x >= cmt.x &&
                      n.y >= cmt.y &&
                      n.x + 180 <= cmt.x + cmt.width &&
                      n.y + 80 <= cmt.y + cmt.height,
                  )
                  .map((n) => ({ id: n.id, x: n.x, y: n.y }));
                gestureRef.current = {
                  kind: 'comment',
                  commentId: cmt.id,
                  startClientX: e.clientX,
                  startClientY: e.clientY,
                  commentStart: { x: cmt.x, y: cmt.y },
                  enclosedNodes: enclosed,
                  moved: false,
                };
              }}
            >
              <div className="bp-comment-header">{cmt.title}</div>
            </div>
          );
        })}

        {/* SVG Cubic Bezier Wires Layer */}
        <svg className="bp-wires-svg" width="8000" height="8000" viewBox="-2000 -2000 8000 8000">
          <g>
            {activeGraph.links.map((lnk) => {
              const fromNode = nodeMap.get(lnk.fromNodeId);
              const toNode = nodeMap.get(lnk.toNodeId);
              if (!fromNode || !toNode) return null;
              const p1 = getPinPos(fromNode, 'out', lnk.fromPin);
              const p2 = getPinPos(toNode, 'in', lnk.toPin);
              const wireType = outPinTypeMap.get(`${lnk.fromNodeId}:${lnk.fromPin}`) ?? 'any';
              const isExec = wireType === 'exec';
              const isTraced =
                isExec && executedNodeIds.has(lnk.fromNodeId) && executedNodeIds.has(lnk.toNodeId);
              const d = bezierWirePath(p1.x, p1.y, p2.x, p2.y);

              return (
                <g key={lnk.id} className={`bp-wire-group ${isExec ? 'exec' : 'data'} ${isTraced ? 'traced' : ''}`}>
                  {isTraced && (
                    <path
                      d={d}
                      fill="none"
                      stroke={pinColorVar(wireType)}
                      strokeWidth={6.5}
                      strokeOpacity={0.22}
                      strokeLinecap="round"
                    />
                  )}
                  <path
                    d={d}
                    fill="none"
                    stroke={pinColorVar(wireType)}
                    strokeWidth={isExec ? 2.8 : 2.15}
                    strokeOpacity={isExec ? 0.96 : 0.88}
                    strokeLinecap="round"
                  />
                </g>
              );
            })}

            {dragPin && (
              <path
                d={
                  dragPin.direction === 'out'
                    ? bezierWirePath(
                        dragPin.startWorldX,
                        dragPin.startWorldY,
                        dragPin.currentWorldX,
                        dragPin.currentWorldY,
                      )
                    : bezierWirePath(
                        dragPin.currentWorldX,
                        dragPin.currentWorldY,
                        dragPin.startWorldX,
                        dragPin.startWorldY,
                      )
                }
                fill="none"
                stroke={pinColorVar(dragPin.pinType)}
                strokeWidth={dragPin.pinType === 'exec' ? 2.8 : 2.2}
                strokeDasharray="6 4"
                strokeLinecap="round"
              />
            )}

            {marquee && (
              <rect
                x={marquee.x0}
                y={marquee.y0}
                width={Math.max(1, marquee.x1 - marquee.x0)}
                height={Math.max(1, marquee.y1 - marquee.y0)}
                className="bp-marquee-rect"
              />
            )}
          </g>
        </svg>

        {/* Nodes Layer */}
        {displayedNodes.map((node) => (
          <BlueprintNodeCard
            key={node.id}
            node={node}
            doc={doc}
            graph={activeGraph}
            resolveExternal={resolveExternal}
            assets={assets}
            selected={selectedNodeIds.includes(node.id)}
            executed={executedNodeIds.has(node.id)}
            cachedHit={cachedNodeIds.has(node.id)}
            connectedInPins={inConnectedByNode.get(node.id) ?? new Set()}
            connectedOutPins={outConnectedByNode.get(node.id) ?? new Set()}
            compatibleTargetPins={compatibleByNode.get(node.id)}
            onNodePointerDown={handleNodePointerDown}
            onDoubleClickMacro={onOpenMacro}
            onPinPointerDown={handlePinPointerDown}
            onPinPointerUp={handlePinPointerUp}
            onUpdatePinDefault={(nodeId, pinName, value) => {
              onMutateGraph((g) => ({
                ...g,
                nodes: g.nodes.map((n) =>
                  n.id === nodeId ? { ...n, pinDefaults: { ...n.pinDefaults, [pinName]: value } } : n,
                ),
              }));
            }}
            onToggleCollapsePreview={(nodeId, collapsed) => {
              onMutateGraph((g) => ({
                ...g,
                nodes: g.nodes.map((n) => (n.id === nodeId ? { ...n, collapsed } : n)),
              }));
            }}
            onChangeSequenceCount={(nodeId, nextCount) => {
              onMutateGraph((g) => ({
                ...g,
                nodes: g.nodes.map((n) => (n.id === nodeId ? { ...n, sequenceCount: nextCount } : n)),
              }));
            }}
          />
        ))}
      </div>

      {/* Bottom-Left UE5 Graph Watermark & Controls Hint */}
      <div className="bp-canvas-hud-left" aria-hidden="true">
        <span className="bp-watermark">
          {activeGraph.kind === 'macro' ? 'MACRO GRAPH' : doc.scope === 'film' ? 'FILM BLUEPRINT' : 'COMPONENT BLUEPRINT'}
        </span>
        <span className="bp-hud-hints">
          缩放 {Math.round(camera.zoom * 100)}% · 右键搜索节点 · 右键拖拽平移 · 拖拽引脚连线 · Alt+点击断线 · C 注释框
        </span>
      </div>

      {/* Bottom-Right UE5 Interactive Minimap */}
      {minimapData && (
        <div
          className="bp-minimap"
          title="蓝图小地图 · 点击快速定位视口"
          onPointerDown={(e) => {
            e.stopPropagation();
            const rect = e.currentTarget.getBoundingClientRect();
            const rx = (e.clientX - rect.left) / rect.width;
            const ry = (e.clientY - rect.top) / rect.height;
            const wx = minimapData.minX + rx * minimapData.spanX;
            const wy = minimapData.minY + ry * minimapData.spanY;
            const canvasRect = containerRef.current?.getBoundingClientRect();
            if (canvasRect) {
              setCamera((c) => ({
                ...c,
                panX: canvasRect.width / 2 - wx * c.zoom,
                panY: canvasRect.height / 2 - wy * c.zoom,
              }));
            }
          }}
        >
          <svg viewBox={`${minimapData.minX} ${minimapData.minY} ${minimapData.spanX} ${minimapData.spanY}`}>
            {displayedComments.map((c) => (
              <rect
                key={c.id}
                x={c.x}
                y={c.y}
                width={c.width}
                height={c.height}
                rx={12}
                fill={commentToneVar(c.tone)}
                fillOpacity={0.18}
              />
            ))}
            {displayedNodes.map((n) => {
              const resolved = resolveBlueprintNodePins(n, doc, activeGraph, resolveExternal);
              const toneVar = `var(--vm-bp-hdr-${resolved.headerTone}-a)`;
              return (
                <rect
                  key={n.id}
                  x={n.x}
                  y={n.y}
                  width={n.type === 'var.get' ? 140 : 230}
                  height={n.type === 'var.get' ? 36 : 110}
                  rx={8}
                  fill={toneVar}
                  stroke={selectedNodeIds.includes(n.id) ? 'var(--vm-bp-node-selected)' : 'none'}
                  strokeWidth={14}
                />
              );
            })}
          </svg>
        </div>
      )}

      {contextMenu && (
        <BlueprintContextMenu
          menu={contextMenu}
          doc={doc}
          activeGraph={activeGraph}
          snapshotFiles={snapshotFiles}
          onSelectAction={handleContextAction}
          onClose={() => setContextMenu(null)}
        />
      )}
    </div>
  );
}
