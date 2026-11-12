import { useCallback, useEffect, useMemo, useState } from 'react';
import type { FlowNode, FlowSoundBed } from '../../../core/flow-schema.js';
import type { GenerativeWorkflow } from '../../../core/workflow-schema.js';
import type { StudioContext } from '../types.js';
import type { FlowInspectorTab } from './FlowCapsuleInspector.js';
import {
  discoverFlowFiles,
  findActiveFlowNodeAtFrame,
  type FlowOutlineView,
} from './flow-helpers.js';

export function useFlowPanelState(context: StudioContext) {
  const activeSeq = useMemo(
    () =>
      context.snapshot.sequences.find((s) => s.id === context.snapshot.project.activeSequence) ??
      context.snapshot.sequences[0],
    [context.snapshot],
  );

  const flowFiles = useMemo(
    () => discoverFlowFiles(context.snapshot.files),
    [context.snapshot.files],
  );

  const [selectedFlowPath, setSelectedFlowPath] = useState<string>(
    () => activeSeq?.flowSource ?? flowFiles[0] ?? '',
  );
  const [outline, setOutline] = useState<FlowOutlineView | null>(null);
  const [selectedNodeId, setSelectedNodeId] = useState<string>('');
  const [activeItemByNode, setActiveItemByNode] = useState<Record<string, string>>({});
  const [draftNode, setDraftNode] = useState<FlowNode | null>(null);
  const [draftNodeFile, setDraftNodeFile] = useState<string>('');
  const [inspectorTab, setInspectorTab] = useState<FlowInspectorTab>('capsule');
  const [varsDraft, setVarsDraft] = useState<Record<string, string | number | boolean>>({});
  const [newVarKey, setNewVarKey] = useState('');
  const [newVarVal, setNewVarVal] = useState('');
  const [soundBedDraft, setSoundBedDraft] = useState<FlowSoundBed | null>(null);
  const [previewPng, setPreviewPng] = useState<string>('');
  const [previewLocalSec, setPreviewLocalSec] = useState<number>(0);
  const [busyMsg, setBusyMsg] = useState<string>('');
  const [errorMsg, setErrorMsg] = useState<string>('');
  const [workflowDrawerOpen, setWorkflowDrawerOpen] = useState<boolean>(false);
  const [templateModalTab, setTemplateModalTab] = useState<'library' | 'import' | 'export' | null>(
    null,
  );
  const [activeWorkflowModal, setActiveWorkflowModal] = useState<{
    nodeId?: string;
    workflowPath?: string;
    itemId?: string;
    slot: 'visual' | 'voice';
  } | null>(null);

  const baseScenes = useMemo(
    () =>
      context.snapshot.scenes.filter(
        (_, i) => !context.snapshot.project.scenes[i]?.startsWith('__virtual/flow/'),
      ),
    [context.snapshot],
  );
  const componentFiles = useMemo(
    () =>
      Object.keys(context.snapshot.files)
        .filter((f) => f.startsWith('components/') && f.endsWith('.tsx'))
        .sort(),
    [context.snapshot.files],
  );
  const workflowFiles = useMemo(
    () =>
      Object.keys(context.snapshot.files)
        .filter((f) => f.endsWith('.workflow.json'))
        .sort(),
    [context.snapshot.files],
  );
  const visualAssets = useMemo(
    () => context.snapshot.project.assets.filter((a) => a.type === 'video' || a.type === 'image'),
    [context.snapshot.project.assets],
  );
  const audioAssets = useMemo(
    () => context.snapshot.project.assets.filter((a) => a.type === 'audio'),
    [context.snapshot.project.assets],
  );

  useEffect(() => {
    if (selectedFlowPath && context.snapshot.files[selectedFlowPath] !== undefined) return;
    const next = activeSeq?.flowSource ?? flowFiles[0] ?? '';
    if (next !== selectedFlowPath) setSelectedFlowPath(next);
  }, [activeSeq?.flowSource, context.snapshot.files, flowFiles, selectedFlowPath]);

  const loadOutline = useCallback(
    async (flowPath: string) => {
      if (!flowPath) {
        setOutline(null);
        return;
      }
      try {
        const res = (await context.run('flowOutline', {
          flowPath,
          limit: 200,
          includeVariables: true,
        })) as FlowOutlineView;
        setOutline(res);
        const scalarVars: Record<string, string | number | boolean> = {};
        for (const [k, v] of Object.entries(res.variables ?? {})) {
          if (typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean') {
            scalarVars[k] = v;
          }
        }
        setVarsDraft(scalarVars);
        const rawText = context.snapshot.files[res.flowPath];
        if (rawText) {
          const parsed = JSON.parse(rawText);
          setSoundBedDraft(parsed?.soundBed ?? null);
        }
        setSelectedNodeId((prev) => {
          if (prev && res.items.some((it) => it.id === prev)) return prev;
          return findActiveFlowNodeAtFrame(res.items, context.frame) ?? res.items[0]?.id ?? '';
        });
      } catch (e) {
        setErrorMsg((e as Error).message);
      }
    },
    [context],
  );

  useEffect(() => {
    void loadOutline(selectedFlowPath);
  }, [selectedFlowPath, context.snapshot.revision, loadOutline]);

  useEffect(() => {
    if (!selectedFlowPath || !selectedNodeId) {
      setDraftNode(null);
      setDraftNodeFile('');
      return;
    }
    let cancelled = false;
    void (async () => {
      try {
        const res = await context.run('flowFocus', {
          flowPath: selectedFlowPath,
          nodeId: selectedNodeId,
          neighbors: 1,
        });
        if (cancelled) return;
        setDraftNode(structuredClone(res.node));
        setDraftNodeFile(res.nodeFile ?? '');
        setPreviewPng('');
      } catch {}
    })();
    return () => {
      cancelled = true;
    };
  }, [selectedFlowPath, selectedNodeId, context.snapshot.revision, context]);

  const playheadNodeId = useMemo(
    () => (outline ? findActiveFlowNodeAtFrame(outline.items, context.frame) : undefined),
    [outline, context.frame],
  );

  const boundVisualWorkflow = useMemo<GenerativeWorkflow | null>(() => {
    if (!draftNode || draftNode.type !== 'shot' || draftNode.visual.kind !== 'workflow') {
      return null;
    }
    const raw = context.snapshot.files[draftNode.visual.workflow];
    if (!raw) return null;
    try {
      const parsed = JSON.parse(raw) as GenerativeWorkflow;
      return parsed?.kind === 'generative-workflow' ? parsed : null;
    } catch {
      return null;
    }
  }, [draftNode, context.snapshot.files]);

  return {
    activeSeq,
    flowFiles,
    selectedFlowPath,
    setSelectedFlowPath,
    outline,
    loadOutline,
    selectedNodeId,
    setSelectedNodeId,
    activeItemByNode,
    setActiveItemByNode,
    draftNode,
    setDraftNode,
    draftNodeFile,
    inspectorTab,
    setInspectorTab,
    varsDraft,
    setVarsDraft,
    newVarKey,
    setNewVarKey,
    newVarVal,
    setNewVarVal,
    soundBedDraft,
    setSoundBedDraft,
    previewPng,
    setPreviewPng,
    previewLocalSec,
    setPreviewLocalSec,
    busyMsg,
    setBusyMsg,
    errorMsg,
    setErrorMsg,
    workflowDrawerOpen,
    setWorkflowDrawerOpen,
    templateModalTab,
    setTemplateModalTab,
    activeWorkflowModal,
    setActiveWorkflowModal,
    baseScenes,
    componentFiles,
    workflowFiles,
    visualAssets,
    audioAssets,
    playheadNodeId,
    boundVisualWorkflow,
  };
}
