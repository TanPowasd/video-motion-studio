import React, { lazy, Suspense, useCallback, useEffect, useState } from 'react';
import './desktop-api.js';
import { Icon } from './Icons.js';
import { McpConnectionButton } from './McpConnection.js';
import { NewProjectForm, ProjectActions } from './project-actions.js';
import { RemoteCollaborationButton } from './remote-indicator.js';
import { ThemeSwitch } from './ThemeSwitch.js';
import type { ProjectHome as HomeData } from '../core/project-creation.js';
import './project-home.css';
import { NewImageDialog } from './still/NewImageDialog.js';

export { NewProjectForm, ProjectActions };

const RemoteCloneForm = lazy(() =>
  import('./RemoteCollaboration.js').then((m) => ({ default: m.RemoteCloneForm })),
);

export function NewImageProject({ onCancel }: { onCancel: () => void }) {
  const [directory, setDirectory] = useState('');
  useEffect(() => {
    window.vmotionDesktop
      ?.projectHome()
      .then((data) => setDirectory(data.directory))
      .catch(() => {});
  }, []);
  return (
    <NewImageDialog
      mode="project"
      initialDirectory={directory}
      onCancel={onCancel}
      pickDirectory={(current) => window.vmotionDesktop!.pickProjectDirectory(current)}
      onSubmit={async (settings) => {
        if (!window.vmotionDesktop) throw new Error('请在桌面版新建图片项目');
        await window.vmotionDesktop.createProject({
          name: settings.name,
          directory: settings.directory!,
          kind: 'still',
          ...(settings.preset ? { preset: settings.preset } : {}),
          stillTemplate: settings.template,
          width: settings.width,
          height: settings.height,
        });
      }}
    />
  );
}

export function ProjectHome() {
  const [home, setHome] = useState<HomeData>(),
    [creating, setCreating] = useState(false),
    [creatingImage, setCreatingImage] = useState(false),
    [cloningRemote, setCloningRemote] = useState(false);
  const [error, setError] = useState(''),
    [busy, setBusy] = useState(false);
  useEffect(() => {
    window.vmotionDesktop
      ?.projectHome()
      .then(setHome)
      .catch((error) => setError(error.message));
  }, []);
  const open = useCallback(async (root?: string) => {
    setBusy(true);
    setError('');
    try {
      await window.vmotionDesktop!.openProject(root);
    } catch (error) {
      setError((error as Error).message);
    } finally {
      setBusy(false);
    }
  }, []);
  useEffect(() => {
    const listener = (event: KeyboardEvent) => {
      if (
        busy ||
        creating ||
        creatingImage ||
        cloningRemote ||
        !(event.ctrlKey || event.metaKey) ||
        event.altKey
      )
        return;
      if (event.key.toLowerCase() === 'n' && event.shiftKey) {
        event.preventDefault();
        setCreatingImage(true);
        return;
      }
      if (event.shiftKey) return;
      if (event.key.toLowerCase() === 'n') {
        event.preventDefault();
        setCreating(true);
      }
      if (event.key.toLowerCase() === 'o') {
        event.preventDefault();
        void open();
      }
    };
    window.addEventListener('keydown', listener);
      return () => window.removeEventListener('keydown', listener);
  }, [open, busy, creating, creatingImage, cloningRemote]);
  return (
    <main className="project-home">
      <header>
        <div className="brand">
          <div className="brand-mark">V</div>
          <span className="brand-name">Vmotion</span>
        </div>
        <span>本地创作工作站</span>
        <div className="project-home-tools">
          <ThemeSwitch compact />
          <RemoteCollaborationButton />
          <McpConnectionButton />
        </div>
      </header>
      <div className="project-home-content">
        <section className="project-home-intro">
          <div className="project-home-eyebrow">PROJECTS / 项目</div>
          <h1>从一个新项目开始</h1>
          <p>动画、剪辑、音乐、绘画与平面图片，共用一个可编辑工程。</p>
          <div className="project-home-buttons">
            <button
              className="primary"
              disabled={busy || !window.vmotionDesktop}
              onClick={() => setCreating(true)}
            >
              <Icon name="plus" />
              新建项目 <kbd>Ctrl N</kbd>
            </button>
            <button
              className="secondary"
              disabled={busy || !window.vmotionDesktop}
              onClick={() => setCreatingImage(true)}
              title="海报、封面、缩略图与社交图片"
            >
              <Icon name="image" />
              新建图片 <kbd>Ctrl Shift N</kbd>
            </button>
            <button
              className="secondary"
              disabled={busy || !window.vmotionDesktop}
              onClick={() => open()}
            >
              <Icon name="folder" />
              打开项目 <kbd>Ctrl O</kbd>
            </button>
            <button
              className="secondary"
              disabled={busy || !window.vmotionDesktop}
              onClick={() => setCloningRemote(true)}
              title="连接局域网 / IPv6 远程协作主机，克隆并打开工程"
            >
              <Icon name="link" />
              连接远程项目
            </button>
          </div>
        </section>
        <section className="project-home-recent">
          <h2>最近项目</h2>
          {home?.recent.length ? (
            <div className="recent-projects">
              {home.recent.map((entry) => (
                <button
                  key={entry.root}
                  disabled={busy || entry.available === false}
                  onClick={() => open(entry.root)}
                  title={entry.root}
                >
                  <div className="recent-project-icon">
                    <Icon name="scene" size={23} />
                  </div>
                  <span className="recent-project-detail">
                    <strong>{entry.name}</strong>
                    <span>{entry.root}</span>
                  </span>
                  <span className="recent-project-date">
                    {entry.available === false
                      ? '文件夹已移动或删除'
                      : new Date(entry.openedAt).toLocaleDateString('zh-CN')}
                  </span>
                  <Icon name="arrow" size={15} />
                </button>
              ))}
            </div>
          ) : (
            <div className="recent-empty">
              <Icon name="folder" size={28} />
              <p>还没有打开过项目</p>
              <span>创建空白工程，或打开含 project.vmotion.json 的项目文件夹。</span>
            </div>
          )}
        </section>
        {error && (
          <p className="project-form-error" role="alert">
            {error}
          </p>
        )}
        {!window.vmotionDesktop && <p className="project-form-hint">请在桌面版新建或打开项目。</p>}
      </div>
      <footer>所有项目保存在本机 · 无需账号</footer>
      {creating && (
        <div className="project-modal" role="dialog" aria-modal="true" aria-label="新建项目">
          <NewProjectForm onCancel={() => setCreating(false)} />
        </div>
      )}
      {creatingImage && (
        <div className="project-modal" role="dialog" aria-modal="true" aria-label="新建图片">
          <NewImageProject onCancel={() => setCreatingImage(false)} />
        </div>
      )}
      {cloningRemote && (
        <div className="project-modal" role="dialog" aria-modal="true" aria-label="连接远程项目">
          <Suspense fallback={null}>
            <RemoteCloneForm onCancel={() => setCloningRemote(false)} />
          </Suspense>
        </div>
      )}
    </main>
  );
}
