import { lazy, Suspense, useState, useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import './theme.css';
import { startTheme } from './theme.js';
startTheme();
import { McpConnection } from './McpConnection.js';
import type { RemoteCollabTab } from './remote-indicator.js';
import { Tooltips } from './Tooltips.js';
import { loadRuntimeFonts } from './runtime-fonts.js';
// Font requests must not extend Electron's initial loadURL/switch transaction.
if (document.readyState === 'complete') void loadRuntimeFonts();
else window.addEventListener('load', () => void loadRuntimeFonts(), { once: true });

const ProjectHome = lazy(() =>
  import('./ProjectHome.js').then((m) => ({ default: m.ProjectHome })),
);
const WorkbenchShell = lazy(async () => {
  const [{ Workbench }, { WorkbenchProvider }] = await Promise.all([
    import('./Workbench.js'),
    import('./state/workbench-store.js'),
  ]);
  return {
    default: function WorkbenchRoute() {
      return (
        <WorkbenchProvider>
          <Workbench />
        </WorkbenchProvider>
      );
    },
  };
});
const LazyRemoteCollaboration = lazy(() =>
  import('./RemoteCollaboration.js').then((m) => ({ default: m.RemoteCollaboration })),
);

function RemoteCollaborationGate() {
  const [launch, setLaunch] = useState<{ seq: number; tab?: RemoteCollabTab } | null>(null);
  useEffect(() => {
    const show = (ev: Event) => {
      const detail = (ev as CustomEvent<{ tab?: RemoteCollabTab } | undefined>).detail;
      setLaunch((prev) => ({ seq: (prev?.seq ?? 0) + 1, tab: detail?.tab }));
    };
    window.addEventListener('vmotion:remote-collab', show);
    document.documentElement.dataset.remoteCollabReady = 'true';
    return () => {
      delete document.documentElement.dataset.remoteCollabReady;
      window.removeEventListener('vmotion:remote-collab', show);
    };
  }, []);
  if (!launch) return null;
  return (
    <Suspense fallback={null}>
      <LazyRemoteCollaboration
        initialOpen
        launchSeq={launch.seq}
        initialTab={launch.tab}
        viaGate
      />
    </Suspense>
  );
}

function Root() {
  const [route, setRoute] = useState(location.hash);
  useEffect(() => {
    const changed = () => setRoute(location.hash);
    window.addEventListener('hashchange', changed);
    return () => window.removeEventListener('hashchange', changed);
  }, []);
  // Music is one of the Studio modes: the shell renders the music workspace itself so the
  // scene strip, change feed and selection persist across mode switches.
  const workspace = route.startsWith('#/welcome') ? <ProjectHome /> : <WorkbenchShell />;
  return (
    <>
      {workspace}
      <McpConnection />
      <RemoteCollaborationGate />
      <Tooltips />
    </>
  );
}
createRoot(document.getElementById('root')!).render(
  <Suspense
    fallback={
      <div className="workspace-loading" role="status">
        <span className="vm-spinner" />
        正在打开工作区…
      </div>
    }
  >
    <Root />
  </Suspense>,
);
