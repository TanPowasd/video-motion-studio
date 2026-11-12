import React, { useCallback, useEffect, useState } from 'react';
import './desktop-api.js';
import { rpcTyped } from './state/rpc-client.js';

export type RemoteCollabTab = 'host' | 'client';

export function openRemoteCollaboration(tab?: RemoteCollabTab) {
  window.dispatchEvent(new CustomEvent('vmotion:remote-collab', { detail: { tab } }));
}

export function notifyRemoteStateChanged() {
  window.dispatchEvent(new Event('vmotion:remote-state-changed'));
}

export function useRemoteIndicator() {
  const [info, setInfo] = useState<{ hosting: boolean; port?: number; boundUrl?: string }>({
    hosting: false,
  });
  const refresh = useCallback(async () => {
    try {
      const [hostRes, localRes] = await Promise.all([
        window.vmotionDesktop?.remoteHostStatus?.().catch(() => undefined),
        rpcTyped('remoteStatus', { localOnly: true }).catch(() => undefined),
      ]);
      const hosting = Boolean(
        hostRes?.running || (localRes && 'server' in localRes && localRes.server?.enabled),
      );
      const port =
        hostRes?.port ??
        (localRes && 'server' in localRes && localRes.server?.enabled
          ? localRes.server.port
          : undefined);
      const boundUrl =
        localRes && 'binding' in localRes && localRes.binding?.url
          ? localRes.binding.url
          : undefined;
      setInfo({ hosting, port, boundUrl });
    } catch {
      /* ignore when no project open */
    }
  }, []);

  useEffect(() => {
    void refresh();
    window.addEventListener('vmotion:remote-state-changed', refresh);
    return () => window.removeEventListener('vmotion:remote-state-changed', refresh);
  }, [refresh]);

  return info;
}

export function RemoteCollaborationButton() {
  return (
    <button onClick={() => openRemoteCollaboration()} aria-label="远程协作">
      远程协作
    </button>
  );
}
