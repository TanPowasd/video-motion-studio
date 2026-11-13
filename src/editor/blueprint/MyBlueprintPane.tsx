import React from 'react';
import type { BlueprintDocument, BlueprintVariable } from '../../core/blueprint/index.js';
import { Icon } from '../Icons.js';
import { pinColorVar, pinTypeLabel } from './ui-model.js';

export interface BlueprintFileEntry {
  file: string;
  doc: BlueprintDocument;
}

export interface MyBlueprintPaneProps {
  entries: BlueprintFileEntry[];
  activeFile: string;
  activeDoc?: BlueprintDocument;
  activeGraphId: string;
  selectedNodeId?: string;
  selectedVarName?: string;
  busy: boolean;
  onSelectBlueprint: (file: string) => void;
  onSelectGraph: (graphId: string) => void;
  onDecomposeTimeline: () => void;
  onCreateStarter: () => void;
  onJumpToAiNode: (graphId: string, nodeId: string) => void;
  onSelectVariable: (varName: string) => void;
  onAddVariable: () => void;
  onToggleVarExposed: (varName: string, nextExposed: boolean) => void;
  onSpawnVarNode: (varName: string, mode: 'get' | 'set') => void;
}

export function MyBlueprintPane({
  entries,
  activeFile,
  activeDoc,
  activeGraphId,
  selectedNodeId,
  selectedVarName,
  busy,
  onSelectBlueprint,
  onSelectGraph,
  onDecomposeTimeline,
  onCreateStarter,
  onJumpToAiNode,
  onSelectVariable,
  onAddVariable,
  onToggleVarExposed,
  onSpawnVarNode,
}: MyBlueprintPaneProps) {
  const aiNodes = React.useMemo(() => {
    if (!activeDoc) return [];
    const list: Array<{
      graphId: string;
      nodeId: string;
      title: string;
      status: string;
      requirement: string;
    }> = [];
    for (const g of activeDoc.graphs) {
      for (const n of g.nodes) {
        if (n.type !== 'ai.requirement') continue;
        let reqText = String(n.pinDefaults.requirement ?? '').trim();
        if (!reqText) {
          const link = g.links.find((l) => l.toNodeId === n.id && l.toPin === 'requirement');
          const src = link ? g.nodes.find((sn) => sn.id === link.fromNodeId) : undefined;
          if (src?.type === 'var.get' && src.variableName) {
            reqText = Object.hasOwn(activeDoc.instanceValues, src.variableName)
              ? String(activeDoc.instanceValues[src.variableName] ?? '').trim()
              : String(
                  activeDoc.variables.find((v) => v.name === src.variableName)?.defaultValue ?? '',
                ).trim();
          }
        }
        list.push({
          graphId: g.id,
          nodeId: n.id,
          title: n.title || 'AI 要求节点 (MCP)',
          status: n.aiTask?.status ?? 'pending',
          requirement: reqText,
        });
      }
    }
    return list;
  }, [activeDoc]);

  const renderBlueprintItem = (entry: BlueprintFileEntry) => {
    const isCurrent = entry.file === activeFile;
    const macros = entry.doc.graphs.filter((g) => g.kind === 'macro');
    const eventGraphId =
      entry.doc.graphs.find((g) => g.kind === 'eventGraph')?.id ??
      entry.doc.graphs[0]?.id ??
      'event-graph';
    const aiCount = entry.doc.graphs.reduce(
      (sum, g) => sum + g.nodes.filter((n) => n.type === 'ai.requirement').length,
      0,
    );
    const exposedCount = entry.doc.variables.filter((v) => v.instanceEditable).length;

    return (
      <div key={entry.file} className="bp-tree-entry">
        <button
          type="button"
          className={`bp-tree-row ${isCurrent && activeGraphId === eventGraphId ? 'active' : ''}`}
          onClick={() => {
            if (!isCurrent) onSelectBlueprint(entry.file);
            else onSelectGraph(eventGraphId);
          }}
          title={entry.file}
        >
          <span className={`bp-scope-dot ${entry.doc.scope}`} />
          <span className="bp-tree-name">{entry.doc.name}</span>
          <span className="bp-tree-meta">
            {aiCount > 0 ? `${aiCount} AI` : exposedCount > 0 ? `${exposedCount} 公开` : ''}
          </span>
        </button>

        {isCurrent && macros.length > 0 && (
          <div className="bp-subgraphs">
            <button
              type="button"
              className={`bp-subgraph-row ${activeGraphId === eventGraphId ? 'active' : ''}`}
              onClick={() => onSelectGraph(eventGraphId)}
            >
              <Icon name="blueprint" size={12} />
              <span>EventGraph（主事件图）</span>
            </button>
            {macros.map((m) => (
              <button
                key={m.id}
                type="button"
                className={`bp-subgraph-row ${activeGraphId === m.id ? 'active' : ''}`}
                onClick={() => onSelectGraph(m.id)}
              >
                <Icon name="macro" size={12} />
                <span>{m.name}</span>
              </button>
            ))}
          </div>
        )}
      </div>
    );
  };

  return (
    <aside className="bp-left-pane" aria-label="我的蓝图">
      <div className="bp-pane-titlebar">
        <strong>我的蓝图 (My Blueprint)</strong>
      </div>

      {/* 1. Graphs & Blueprints Section */}
      <section className="bp-section bp-section-graphs">
        <header className="bp-section-hdr">
          <span>蓝图与子图 (GRAPHS)</span>
          <div className="bp-hdr-btns">
            <button
              type="button"
              className="bp-hdr-add"
              disabled={busy}
              title="将当前序列时间线拆解为连线节点图"
              onClick={onDecomposeTimeline}
            >
              ⇄ 拆解
            </button>
            <button
              type="button"
              className="bp-hdr-add"
              disabled={busy}
              title="新建带示例拆分、AI 要求与动效转场的时间线蓝图"
              onClick={onCreateStarter}
            >
              + 新建
            </button>
          </div>
        </header>

        <div className="bp-section-body">
          {entries.length === 0 ? (
            <div className="bp-empty-note">暂无蓝图文件</div>
          ) : (
            entries.map(renderBlueprintItem)
          )}
        </div>
      </section>

      {/* 2. MCP AI Requirement Nodes Quick List */}
      <section className="bp-section bp-section-aitasks">
        <header className="bp-section-hdr">
          <span>AI 要求节点 (MCP · {aiNodes.length})</span>
        </header>
        <div className="bp-section-body">
          {aiNodes.length === 0 ? (
            <div className="bp-empty-note">右键画布或在片段后串入「AI 要求节点」供外部 MCP AI 读取</div>
          ) : (
            aiNodes.map((item) => (
              <button
                key={item.nodeId}
                type="button"
                className={`bp-aitask-row ${selectedNodeId === item.nodeId ? 'selected' : ''}`}
                onClick={() => onJumpToAiNode(item.graphId, item.nodeId)}
              >
                <span className={`bp-aitask-dot ${item.status}`} />
                <div className="bp-aitask-texts">
                  <strong>{item.title}</strong>
                  <span>{item.requirement || '（点击填写要求）'}</span>
                </div>
              </button>
            ))
          )}
        </div>
      </section>

      {/* 3. Variables Section */}
      <section className="bp-section bp-section-vars">
        <header className="bp-section-hdr">
          <span>变量 (VARIABLES)</span>
          <button
            type="button"
            className="bp-hdr-add"
            disabled={!activeDoc || busy}
            title="在当前蓝图中添加类型化变量"
            onClick={onAddVariable}
          >
            + 变量
          </button>
        </header>

        <div className="bp-section-body">
          {!activeDoc || activeDoc.variables.length === 0 ? (
            <div className="bp-empty-note">点击「+ 变量」定义可复用或公开的参数</div>
          ) : (
            activeDoc.variables.map((v: BlueprintVariable) => {
              const selected = selectedVarName === v.name;
              return (
                <div
                  key={v.name}
                  className={`bp-var-row ${selected ? 'selected' : ''}`}
                  onClick={() => onSelectVariable(v.name)}
                >
                  <span
                    className={`bp-var-pill ${v.isArray ? 'array' : 'scalar'}`}
                    style={{ '--bp-pill-color': pinColorVar(v.type) } as React.CSSProperties}
                    title={pinTypeLabel(v.type, v.isArray)}
                  />
                  <div className="bp-var-labels">
                    <span className="bp-var-title">{v.label || v.name}</span>
                    <span className="bp-var-key">{v.name}</span>
                  </div>
                  <div className="bp-var-actions" onClick={(e) => e.stopPropagation()}>
                    <button
                      type="button"
                      className="bp-var-chip get"
                      title="向画布插入纯函数读取节点 (Get)"
                      onClick={() => onSpawnVarNode(v.name, 'get')}
                    >
                      Get
                    </button>
                    <button
                      type="button"
                      className="bp-var-chip set"
                      title="向画布插入执行流写入节点 (Set)"
                      onClick={() => onSpawnVarNode(v.name, 'set')}
                    >
                      Set
                    </button>
                    <button
                      type="button"
                      className={`bp-eye-btn ${v.instanceEditable ? 'exposed' : ''}`}
                      aria-label={v.instanceEditable ? '取消公开变量' : '公开为实例可编辑参数'}
                      title={
                        v.instanceEditable
                          ? '已公开：出现在实例填参页与 MCP AI 上下文（点击隐藏）'
                          : '私有变量：点击眼睛图标公开为每期可改参数'
                      }
                      onClick={() => onToggleVarExposed(v.name, !v.instanceEditable)}
                    >
                      <Icon name={v.instanceEditable ? 'eye' : 'eyeOff'} size={14} />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </section>
    </aside>
  );
}
