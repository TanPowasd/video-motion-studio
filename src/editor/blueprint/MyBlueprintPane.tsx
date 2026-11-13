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
  selectedVarName?: string;
  busy: boolean;
  onSelectBlueprint: (file: string) => void;
  onSelectGraph: (graphId: string) => void;
  onCreateBlueprint: (scope: 'film' | 'component') => void;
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
  selectedVarName,
  busy,
  onSelectBlueprint,
  onSelectGraph,
  onCreateBlueprint,
  onSelectVariable,
  onAddVariable,
  onToggleVarExposed,
  onSpawnVarNode,
}: MyBlueprintPaneProps) {
  const filmEntries = entries.filter((e) => e.doc.scope === 'film');
  const compEntries = entries.filter((e) => e.doc.scope === 'component');

  const renderBlueprintItem = (entry: BlueprintFileEntry) => {
    const isCurrent = entry.file === activeFile;
    const macros = entry.doc.graphs.filter((g) => g.kind === 'macro');
    const eventGraphId =
      entry.doc.graphs.find((g) => g.kind === 'eventGraph')?.id ??
      entry.doc.graphs[0]?.id ??
      'event-graph';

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
            {entry.doc.variables.filter((v) => v.instanceEditable).length > 0
              ? `${entry.doc.variables.filter((v) => v.instanceEditable).length} 公开`
              : ''}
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

      {/* Graphs & Blueprints Section */}
      <section className="bp-section bp-section-graphs">
        <header className="bp-section-hdr">
          <span>图表 (GRAPHS)</span>
          <div className="bp-hdr-btns">
            <button
              type="button"
              className="bp-hdr-add"
              disabled={busy}
              title="新建全片成片蓝图 (Event Build Film ▷)"
              onClick={() => onCreateBlueprint('film')}
            >
              + 全片
            </button>
            <button
              type="button"
              className="bp-hdr-add"
              disabled={busy}
              title="新建动态包装组件蓝图 (Event Construct ▷)"
              onClick={() => onCreateBlueprint('component')}
            >
              + 组件
            </button>
          </div>
        </header>

        <div className="bp-section-body">
          <div className="bp-group-caption">全片成片蓝图 · FILM</div>
          {filmEntries.length === 0 ? (
            <div className="bp-empty-note">暂无全片蓝图</div>
          ) : (
            filmEntries.map(renderBlueprintItem)
          )}

          <div className="bp-group-caption">动态组件蓝图 · COMPONENT</div>
          {compEntries.length === 0 ? (
            <div className="bp-empty-note">暂无组件蓝图</div>
          ) : (
            compEntries.map(renderBlueprintItem)
          )}
        </div>
      </section>

      {/* Variables Section */}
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
                          ? '已公开：出现在实例填参页与组件参数面板（点击隐藏）'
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
