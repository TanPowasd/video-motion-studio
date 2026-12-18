import React from 'react';
import {
  CubeIcon,
  FilmIcon,
  FolderIcon,
  InboxIcon,
  MusicNoteIcon,
  PlayIcon,
  SparkIcon,
} from './Icons';

interface ProjectHomeProps {
  open: boolean;
  currentProjectName: string;
  currentProjectPath: string;
  onClose: () => void;
  onCreateTemplate: (template: string) => void;
  onOpenLocal: () => void;
  onOpenMcp: () => void;
}

const STARTER_CARDS = [
  {
    template: 'tsx-pv',
    title: '动效与 PV 工程',
    desc: 'TSX 代码驱动、2D/3D 几何排版与音画同步，最适合让 AI 写整支 PV。',
    badge: '最常用',
    icon: <SparkIcon size={18} />,
  },
  {
    template: 'nle-edit',
    title: '多轨剪辑与调色',
    desc: '多轨切剪、J/L Cut、自动切气口、抠像与三色轮一级调色。',
    badge: '剪辑',
    icon: <FilmIcon size={18} />,
  },
  {
    template: 'music-pv',
    title: '音乐编曲与配乐',
    desc: '16/32 步进鼓机、钢琴卷帘、合成器与混音台，可导出 MIDI 与分轨。',
    badge: '音乐',
    icon: <MusicNoteIcon size={18} />,
  },
  {
    template: 'model3d',
    title: '参数化 3D 建模',
    desc: '程序化几何、PBR 材质与骨骼动画，一键无损导出到 Blender (.glb)。',
    badge: '3D',
    icon: <CubeIcon size={18} />,
  },
];

export const ProjectHome: React.FC<ProjectHomeProps> = ({
  open,
  currentProjectName,
  currentProjectPath,
  onClose,
  onCreateTemplate,
  onOpenLocal,
  onOpenMcp,
}) => {
  if (!open) return null;

  return (
    <div className="vm-home-overlay" role="dialog" aria-modal="true" aria-label="开始使用 Vmotion Studio">
      <div className="vm-home-sheet">
        <header className="vm-home-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <div className="st-logo" aria-hidden>
              <i />
            </div>
            <div>
              <div style={{ fontSize: 15, fontWeight: 600, color: 'var(--text-primary)' }}>Vmotion Studio</div>
              <div style={{ fontSize: 11.5, color: 'var(--text-muted)' }}>本地 AI 协同创作工作站 · 无需账号</div>
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <button type="button" className="st-pill" onClick={onOpenMcp}>
              <i className="st-dot" />
              <span>连接外部 AI / MCP</span>
            </button>
            <button type="button" className="pill-btn" onClick={onOpenLocal}>
              <FolderIcon size={13} />
              <span>打开本地工程…</span>
            </button>
            <button type="button" className="st-export-btn" style={{ height: 34, padding: '0 14px' }} onClick={onClose}>
              <PlayIcon size={12} />
              <span>进入画布</span>
            </button>
          </div>
        </header>

        <div className="vm-home-body">
          <section className="vm-home-hero">
            <h1>从一个新项目开始</h1>
            <p>
              外部 AI（Claude / Cursor / Antigravity）通过项目文件或 MCP 负责写代码、剪辑、编曲与建模；
              你在这个界面实时审片、拖动微调、或直接在画面上框选给 AI 派单。
            </p>
          </section>

          <section className="vm-home-grid" aria-label="选择新建模板">
            {STARTER_CARDS.map((card) => (
              <button
                key={card.template}
                type="button"
                className="vm-home-card"
                onClick={() => {
                  onCreateTemplate(card.template);
                  onClose();
                }}
              >
                <div className="vm-home-card-top">
                  <span className="vm-home-card-icon">{card.icon}</span>
                  <span className="tag">{card.badge}</span>
                </div>
                <strong className="vm-home-card-title">{card.title}</strong>
                <span className="vm-home-card-desc">{card.desc}</span>
              </button>
            ))}
          </section>

          <section className="vm-home-steps" aria-label="三步快速上手">
            <div className="vm-home-step">
              <span className="vm-step-num">1</span>
              <div>
                <strong>让外部 AI 创作</strong>
                <p>点右上角「连接外部 AI / MCP」复制配置，或直接把工程路径发给 AI 让它改源码，保存后 50ms 自动刷新画面。</p>
              </div>
            </div>
            <div className="vm-home-step">
              <span className="vm-step-num">2</span>
              <div>
                <strong>看到不满意，指哪改哪</strong>
                <p>在画布下方点「框选给 AI」或「涂抹给 AI」，圈出区域写一句人话派单，外部 AI 会直接收到位置掩码与截图。</p>
              </div>
            </div>
            <div className="vm-home-step">
              <span className="vm-step-num">3</span>
              <div>
                <strong>自己手调、写回并出片</strong>
                <p>可在画面里直接拖动元素位置、在右侧微调参数或切到「调色」调三色轮，最后点右上角「导出」生成成品。</p>
              </div>
            </div>
          </section>
        </div>

        <footer className="vm-home-footer">
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            <InboxIcon size={12} />
            <span>当前已载入：{currentProjectName}</span>
            <span className="mono" style={{ color: 'var(--text-faint)' }}>{currentProjectPath}</span>
          </span>
          <button type="button" className="pill-btn" onClick={onClose}>
            直接继续编辑当前项目 →
          </button>
        </footer>
      </div>
    </div>
  );
};
