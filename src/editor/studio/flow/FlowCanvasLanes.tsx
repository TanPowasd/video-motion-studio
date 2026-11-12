import React from 'react';
import type { FlowNode } from '../../../core/flow-schema.js';
import { Icon } from '../../Icons.js';
import { shortCapsuleFile, type FlowOutlineNodeItem } from './flow-helpers.js';

export interface FlowCanvasLanesProps {
  flowPath: string;
  spineItems: FlowOutlineNodeItem[];
  overlayItems: FlowOutlineNodeItem[];
  draftItems: FlowOutlineNodeItem[];
  selectedNodeId: string;
  playheadNodeId?: string;
  busyMsg: string;
  onSelectCapsule: (nodeId: string) => void;
  onAddNode: (kind: FlowNode['type']) => void;
  onMoveSpine: (nodeId: string, delta: -1 | 1) => void;
  onRestoreDraft: (item: FlowOutlineNodeItem) => void;
}

export function FlowCanvasLanes({
  spineItems,
  overlayItems,
  draftItems,
  selectedNodeId,
  playheadNodeId,
  busyMsg,
  onSelectCapsule,
  onAddNode,
  onMoveSpine,
  onRestoreDraft,
}: FlowCanvasLanesProps) {
  return (
    <section className="flow-canvas-pane" aria-label="逻辑场景流画布">
      <header className="flow-lane-header">
        <strong>节点编排画布</strong>
        <div className="flow-add-bar">
          <button className="secondary" onClick={() => onAddNode('shot')}>
            + 镜头胶囊 (Shot)
          </button>
          <button className="secondary" onClick={() => onAddNode('transcript-cut')}>
            + 口播粗剪 (Transcript)
          </button>
          <button className="secondary" onClick={() => onAddNode('beat-cut')}>
            + 踩点快剪 (Beat)
          </button>
          <button
            className="secondary"
            disabled={spineItems.length === 0}
            onClick={() => onAddNode('broll-overlay')}
          >
            + B-Roll 覆叠
          </button>
        </div>
      </header>

      {overlayItems.length > 0 && (
        <div className="flow-lane overlay-lane">
          <span className="flow-lane-label">锚定覆叠轨 (B-Roll Overlays · 随主干自动漂移)</span>
          <div className="flow-card-row">
            {overlayItems.map((item) => {
              const isSelected = item.id === selectedNodeId;
              const isPlayhead = item.id === playheadNodeId;
              return (
                <div
                  key={item.id}
                  role="button"
                  tabIndex={0}
                  className={`flow-node-card overlay ${isSelected ? 'selected' : ''} ${isPlayhead ? 'at-playhead' : ''}`}
                  onClick={() => onSelectCapsule(item.id)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') onSelectCapsule(item.id);
                  }}
                >
                  <div className="flow-card-top">
                    <span className="flow-type-tag overlay">B-Roll</span>
                    <code>{shortCapsuleFile(item.file)}</code>
                  </div>
                  <strong>{item.name}</strong>
                  <small>{item.summary}</small>
                  <div className="flow-card-foot">
                    {typeof item.startSeconds === 'number' && (
                      <span>
                        {item.startSeconds.toFixed(1)}s–{item.endSeconds?.toFixed(1)}s
                      </span>
                    )}
                    {isPlayhead && <span className="flow-playhead-pill">当前播放头</span>}
                    {(item.unbaked.visual || item.unbaked.voice) && (
                      <span className="flow-unbaked-pill">待烘焙</span>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      <div className="flow-lane spine-lane">
        <span className="flow-lane-label">主干逻辑流 (Spine · 无绝对帧号顺序编排)</span>
        <div className="flow-spine-chain">
          {spineItems.map((item, idx) => {
            const isSelected = item.id === selectedNodeId;
            const isPlayhead = item.id === playheadNodeId;
            return (
              <React.Fragment key={item.id}>
                {idx > 0 && (
                  <div className="flow-connector" aria-hidden="true">
                    <Icon name="arrow" size={14} />
                  </div>
                )}
                <div
                  role="button"
                  tabIndex={0}
                  className={`flow-node-card ${item.enabled ? '' : 'disabled'} ${isSelected ? 'selected' : ''} ${isPlayhead ? 'at-playhead' : ''}`}
                  onClick={() => onSelectCapsule(item.id)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') onSelectCapsule(item.id);
                  }}
                >
                  <div className="flow-card-top">
                    <span className={`flow-type-tag ${item.type}`}>
                      {item.type === 'shot'
                        ? '镜头'
                        : item.type === 'transcript-cut'
                          ? '口播粗剪'
                          : '踩点快剪'}
                    </span>
                    <code>{shortCapsuleFile(item.file)}</code>
                  </div>
                  <strong>
                    {idx + 1}. {item.name}
                  </strong>
                  <small>{item.summary}</small>
                  <div className="flow-card-foot">
                    {typeof item.startSeconds === 'number' ? (
                      <span>
                        {item.startSeconds.toFixed(1)}s–{item.endSeconds?.toFixed(1)}s (
                        {item.durationFrames}f)
                      </span>
                    ) : (
                      <span>已停用</span>
                    )}
                    {isPlayhead && <span className="flow-playhead-pill">当前播放头</span>}
                    {(item.unbaked.visual || item.unbaked.voice) && (
                      <span className="flow-unbaked-pill">待烘焙</span>
                    )}
                  </div>
                  <div className="flow-card-move" onClick={(e) => e.stopPropagation()}>
                    <button
                      aria-label={`前移 ${item.name}`}
                      disabled={idx === 0 || Boolean(busyMsg)}
                      onClick={() => onMoveSpine(item.id, -1)}
                    >
                      ←
                    </button>
                    <button
                      aria-label={`后移 ${item.name}`}
                      disabled={idx === spineItems.length - 1 || Boolean(busyMsg)}
                      onClick={() => onMoveSpine(item.id, 1)}
                    >
                      →
                    </button>
                  </div>
                </div>
              </React.Fragment>
            );
          })}
        </div>
      </div>

      {draftItems.length > 0 && (
        <div className="flow-lane draft-lane">
          <span className="flow-lane-label">草稿架 (Draft Shelf · 保留在 nodes/ 但未接入时间轴)</span>
          <div className="flow-card-row">
            {draftItems.map((item) => (
              <div
                key={item.id}
                className={`flow-node-card draft ${item.id === selectedNodeId ? 'selected' : ''}`}
                onClick={() => onSelectCapsule(item.id)}
              >
                <div className="flow-card-top">
                  <span className="flow-type-tag">草稿</span>
                  <code>{shortCapsuleFile(item.file)}</code>
                </div>
                <strong>{item.name}</strong>
                <button
                  className="secondary"
                  onClick={(e) => {
                    e.stopPropagation();
                    onRestoreDraft(item);
                  }}
                >
                  重新接入流
                </button>
              </div>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}
