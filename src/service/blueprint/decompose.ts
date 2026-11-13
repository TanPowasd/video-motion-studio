import { VmotionError, type Clip, type Scene, type Sequence, type Snapshot } from '../../core/model.js';
import {
  type BlueprintComment,
  type BlueprintDocument,
  type BlueprintLink,
  type BlueprintNode,
} from '../../core/blueprint/index.js';

interface DetectedTransition {
  clip: Clip;
  scene: Scene;
  fromSceneId: string;
  toSceneId: string;
  style: string;
  direction: string;
}

function detectTransitionClip(snapshot: Snapshot, clip: Clip): DetectedTransition | undefined {
  if (!clip.sceneId) return undefined;
  const scene = snapshot.scenes.find((s) => s.id === clip.sceneId);
  if (!scene || scene.nodes.length !== 1) return undefined;
  const root = scene.nodes[0];
  if (
    root.type !== 'component' ||
    !root.component?.startsWith('components/transitions/') ||
    !root.sceneDependencies ||
    root.sceneDependencies.length < 2
  ) {
    return undefined;
  }
  const src = snapshot.files[root.component] ?? '';
  const styleMatch = /style:\{[^}]*default:"([^"]+)"/.exec(src);
  const dirMatch = /direction:\{[^}]*default:"([^"]+)"/.exec(src);
  return {
    clip,
    scene,
    fromSceneId: root.sceneDependencies[0],
    toSceneId: root.sceneDependencies[1],
    style: styleMatch?.[1] ?? 'crossfade',
    direction: dirMatch?.[1] ?? 'left',
  };
}

export function decomposeSequenceToBlueprint(
  snapshot: Snapshot,
  options: {
    id?: string;
    name?: string;
    sequenceId?: string;
  } = {},
): BlueprintDocument {
  const targetSeqId = options.sequenceId ?? snapshot.project.activeSequence;
  const sequence: Sequence | undefined =
    snapshot.sequences.find((s) => s.id === targetSeqId) ?? snapshot.sequences[0];
  if (!sequence) {
    throw new VmotionError('SEQUENCE_NOT_FOUND', `找不到要拆解的时间线序列: ${targetSeqId}`);
  }

  const nodes: BlueprintNode[] = [];
  const links: BlueprintLink[] = [];
  const comments: BlueprintComment[] = [];
  let linkSeq = 1;
  const addLink = (fromNodeId: string, fromPin: string, toNodeId: string, toPin: string) => {
    links.push({
      id: `l-${linkSeq++}`,
      fromNodeId,
      fromPin,
      toNodeId,
      toPin,
    });
  };

  // Entry + Prepare Sequence
  nodes.push({
    id: 'n-entry',
    type: 'event.buildTimeline',
    x: 60,
    y: 110,
    pinDefaults: {},
  });
  nodes.push({
    id: 'n-prep',
    type: 'timeline.prepareSequence',
    x: 330,
    y: 110,
    pinDefaults: {
      sequenceName: sequence.name,
      clearExisting: true,
      bgColor: snapshot.scenes[0]?.background ?? '#101525',
    },
  });
  addLink('n-entry', 'then', 'n-prep', 'exec');

  let prevExecNode = 'n-prep';
  let prevExecPin = 'then';

  const videoTracks = sequence.tracks.filter((t) => t.type === 'video');
  const audioTracks = sequence.tracks.filter((t) => t.type === 'audio');

  // Collect any transition clips across video tracks
  const transitionMap = new Map<string, DetectedTransition>();
  const transitionClipIds = new Set<string>();
  for (const track of videoTracks) {
    for (const clip of track.clips) {
      const tr = detectTransitionClip(snapshot, clip);
      if (tr) {
        transitionClipIds.add(clip.id);
        transitionMap.set(`${tr.fromSceneId}->${tr.toSceneId}`, tr);
      }
    }
  }

  // Decompose primary and secondary video tracks
  let currentRowY = 110;
  for (const [tIdx, track] of videoTracks.entries()) {
    const sortedClips = [...track.clips]
      .filter((c) => !transitionClipIds.has(c.id))
      .sort((a, b) => a.start - b.start);
    if (sortedClips.length === 0) continue;

    let colX = tIdx === 0 ? 620 : 330;
    const segmentOutputs: Array<{
      clip: Clip;
      outNodeId: string;
      outClipPin: string;
    }> = [];

    for (const [cIdx, clip] of sortedClips.entries()) {
      const segId = `n-seg-${tIdx + 1}-${cIdx + 1}`;
      if (clip.sceneId) {
        const scene = snapshot.scenes.find((s) => s.id === clip.sceneId);
        nodes.push({
          id: segId,
          type: 'timeline.sceneSegment',
          title: `片段 ${cIdx + 1}：${clip.name || scene?.name || clip.sceneId}`,
          x: colX,
          y: currentRowY,
          pinDefaults: {
            sceneId: clip.sceneId,
            label: clip.name || scene?.name || `片段 ${cIdx + 1}`,
            durationFrames: clip.duration,
            sourceIn: Math.round(clip.sourceIn ?? 0),
          },
        });
      } else {
        const asset = snapshot.project.assets.find((a) => a.id === clip.assetId);
        nodes.push({
          id: segId,
          type: 'timeline.assetSegment',
          title: `素材 ${cIdx + 1}：${clip.name || asset?.name || clip.assetId || '媒体'}`,
          x: colX,
          y: currentRowY,
          pinDefaults: {
            assetId: clip.assetId ?? '',
            label: clip.name || asset?.name || `素材 ${cIdx + 1}`,
            durationFrames: clip.duration,
            sourceIn: Math.round(clip.sourceIn ?? 0),
            fit: 'cover',
          },
        });
      }

      addLink(prevExecNode, prevExecPin, segId, 'exec');
      prevExecNode = segId;
      prevExecPin = 'then';
      colX += 300;

      let clipSourceNode = segId;
      let clipSourcePin = 'clip';

      if ((clip.speed && Math.abs(clip.speed - 1) > 0.001) || clip.fadeIn > 0 || clip.fadeOut > 0) {
        const trimId = `${segId}-trim`;
        nodes.push({
          id: trimId,
          type: 'timeline.trimSpeed',
          x: colX,
          y: currentRowY,
          pinDefaults: {
            trimStart: 0,
            trimEnd: 0,
            speed: clip.speed ?? 1,
            fadeIn: clip.fadeIn ?? 0,
            fadeOut: clip.fadeOut ?? 0,
          },
        });
        addLink(prevExecNode, prevExecPin, trimId, 'exec');
        addLink(clipSourceNode, clipSourcePin, trimId, 'clip');
        prevExecNode = trimId;
        prevExecPin = 'then';
        clipSourceNode = trimId;
        clipSourcePin = 'clip';
        colX += 300;
      }

      segmentOutputs.push({
        clip,
        outNodeId: clipSourceNode,
        outClipPin: clipSourcePin,
      });
    }

    // Place or transition-connect segments on this video track
    const trackLabel = track.name || (tIdx === 0 ? '主画面轨' : `画面轨 ${tIdx + 1}`);
    if (segmentOutputs.length === 1) {
      const first = segmentOutputs[0];
      const placeId = `n-place-${tIdx + 1}-1`;
      const gap = Math.max(0, first.clip.start);
      nodes.push({
        id: placeId,
        type: 'timeline.appendTrack',
        x: colX,
        y: currentRowY,
        pinDefaults: {
          trackName: trackLabel,
          gapFrames: gap,
        },
      });
      addLink(prevExecNode, prevExecPin, placeId, 'exec');
      addLink(first.outNodeId, first.outClipPin, placeId, 'clip');
      prevExecNode = placeId;
      prevExecPin = 'then';
      colX += 300;
    } else {
      let placedHead: { nodeId: string; pin: string } | undefined;
      for (let i = 0; i < segmentOutputs.length - 1; i++) {
        const cur = segmentOutputs[i];
        const nxt = segmentOutputs[i + 1];
        const trKey =
          cur.clip.sceneId && nxt.clip.sceneId ? `${cur.clip.sceneId}->${nxt.clip.sceneId}` : '';
        const detectedTr = trKey ? transitionMap.get(trKey) : undefined;
        const overlap = Math.max(0, cur.clip.start + cur.clip.duration - nxt.clip.start);

        if (detectedTr || overlap >= 2) {
          const trId = `n-tr-${tIdx + 1}-${i + 1}`;
          nodes.push({
            id: trId,
            type: 'fx.transition',
            x: colX,
            y: currentRowY,
            pinDefaults: {
              style: detectedTr?.style ?? 'crossfade',
              direction: detectedTr?.direction ?? 'left',
              durationFrames: detectedTr?.clip.duration ?? Math.max(6, overlap),
              trackName: trackLabel,
            },
          });
          addLink(prevExecNode, prevExecPin, trId, 'exec');
          const fromRef = placedHead ?? { nodeId: cur.outNodeId, pin: cur.outClipPin };
          addLink(fromRef.nodeId, fromRef.pin, trId, 'fromClip');
          addLink(nxt.outNodeId, nxt.outClipPin, trId, 'toClip');
          prevExecNode = trId;
          prevExecPin = 'then';
          placedHead = { nodeId: trId, pin: 'tailClip' };
          colX += 300;
        } else {
          if (!placedHead) {
            const p1 = `n-place-${tIdx + 1}-${i + 1}`;
            nodes.push({
              id: p1,
              type: 'timeline.appendTrack',
              x: colX,
              y: currentRowY,
              pinDefaults: {
                trackName: trackLabel,
                gapFrames: i === 0 ? Math.max(0, cur.clip.start) : 0,
              },
            });
            addLink(prevExecNode, prevExecPin, p1, 'exec');
            addLink(cur.outNodeId, cur.outClipPin, p1, 'clip');
            prevExecNode = p1;
            prevExecPin = 'then';
            colX += 300;
          }
          const gap = Math.max(0, nxt.clip.start - (cur.clip.start + cur.clip.duration));
          const p2 = `n-place-${tIdx + 1}-${i + 2}`;
          nodes.push({
            id: p2,
            type: 'timeline.appendTrack',
            x: colX,
            y: currentRowY,
            pinDefaults: {
              trackName: trackLabel,
              gapFrames: gap,
            },
          });
          addLink(prevExecNode, prevExecPin, p2, 'exec');
          addLink(nxt.outNodeId, nxt.outClipPin, p2, 'clip');
          prevExecNode = p2;
          prevExecPin = 'then';
          placedHead = { nodeId: p2, pin: 'placedClip' };
          colX += 300;
        }
      }
    }

    currentRowY += 340;
  }

  // Fallback when sequence currently has no clips yet: add a starter SceneSegment + AI Requirement + Append
  if (nodes.length === 2) {
    const firstScene = snapshot.scenes.find((s) => !s.still) ?? snapshot.scenes[0];
    nodes.push(
      {
        id: 'n-seg-1',
        type: 'timeline.sceneSegment',
        x: 620,
        y: 110,
        pinDefaults: {
          sceneId: firstScene?.id ?? '',
          label: firstScene?.name ?? '主段落',
          durationFrames: firstScene?.duration ?? 120,
          sourceIn: 0,
        },
      },
      {
        id: 'n-ai-1',
        type: 'ai.requirement',
        x: 920,
        y: 110,
        pinDefaults: {
          referenceAsset: '',
          requirement: '为此段落补充开场视觉主体与错位入场动效',
          deliverable: 'modify-scene',
          durationFrames: firstScene?.duration ?? 120,
          styleNotes: '',
        },
        aiTask: { status: 'pending', deliverable: 'modify-scene' },
      },
      {
        id: 'n-place-1',
        type: 'timeline.appendTrack',
        x: 1230,
        y: 110,
        pinDefaults: { trackName: '主画面轨', gapFrames: 0 },
      },
    );
    addLink('n-prep', 'then', 'n-seg-1', 'exec');
    addLink('n-seg-1', 'then', 'n-ai-1', 'exec');
    addLink('n-seg-1', 'clip', 'n-ai-1', 'inputClip');
    addLink('n-ai-1', 'then', 'n-place-1', 'exec');
    addLink('n-ai-1', 'clip', 'n-place-1', 'clip');
    prevExecNode = 'n-place-1';
    prevExecPin = 'then';
    currentRowY += 340;
  }

  // Audio clips + Markers row
  const audioClips = audioTracks.flatMap((t) =>
    t.clips.map((clip) => ({ trackName: t.name || '音频轨', clip })),
  );
  if (audioClips.length > 0 || sequence.markers.length > 0) {
    let auxX = 330;
    for (const [idx, item] of audioClips.entries()) {
      const aid = `n-aud-${idx + 1}`;
      nodes.push({
        id: aid,
        type: 'timeline.placeAudio',
        x: auxX,
        y: currentRowY,
        pinDefaults: {
          assetId: item.clip.assetId ?? '',
          trackName: item.trackName,
          startFrame: item.clip.start,
          durationFrames: item.clip.duration,
          volume: item.clip.volume ?? 1,
          fadeIn: item.clip.fadeIn ?? 0,
          fadeOut: item.clip.fadeOut ?? 0,
          duckUnderVoice: Boolean(sequence.mix),
        },
      });
      addLink(prevExecNode, prevExecPin, aid, 'exec');
      prevExecNode = aid;
      prevExecPin = 'then';
      auxX += 300;
    }
    for (const [idx, marker] of sequence.markers.entries()) {
      const mid = `n-mkr-${idx + 1}`;
      nodes.push({
        id: mid,
        type: 'timeline.addMarker',
        x: auxX,
        y: currentRowY,
        pinDefaults: {
          frame: marker.frame,
          label: marker.label,
          kind: marker.kind ?? 'chapter',
        },
      });
      addLink(prevExecNode, prevExecPin, mid, 'exec');
      prevExecNode = mid;
      prevExecPin = 'then';
      auxX += 280;
    }
  }

  return {
    kind: 'blueprint',
    version: 1,
    id: options.id ?? `bp-${sequence.id}`,
    name: options.name ?? `${sequence.name} · 蓝图拆解`,
    description: `由工程序列「${sequence.name}」自动拆解生成，可在片段间插入动效、转场与 MCP AI 要求节点并写回时间线。`,
    scope: 'timeline',
    targetSequenceId: sequence.id,
    variables: [],
    instanceValues: {},
    lockedAssetIds: [],
    graphs: [
      {
        id: 'event-graph',
        name: 'EventGraph',
        kind: 'eventGraph',
        inputs: [],
        outputs: [],
        viewport: { x: 28, y: 36, zoom: 0.8 },
        comments,
        nodes,
        links,
      },
    ],
  };
}
