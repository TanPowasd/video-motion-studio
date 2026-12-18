import type { HostEvent, IpcRequest, StudioCommandMap, StudioMethod } from './types';
import { createMockHost } from './mockHost';

interface NativeWryIpc {
  postMessage: (message: string) => void;
}

declare global {
  interface Window {
    ipc?: NativeWryIpc;
    __VMOTION_STUDIO_EVENT__?: (event: HostEvent | string) => void;
  }
}

type EventListener = (event: HostEvent) => void;

interface PendingCall {
  resolve: (value: unknown) => void;
  reject: (err: Error) => void;
  timer: number;
}

class StudioIpcBridge {
  readonly isNativeHost: boolean;
  private nextId = 1;
  private pending = new Map<number, PendingCall>();
  private listeners = new Set<EventListener>();
  private mockDispatch: ((req: IpcRequest) => void) | null = null;

  constructor() {
    this.isNativeHost = typeof window !== 'undefined' && typeof window.ipc?.postMessage === 'function';

    if (typeof window !== 'undefined') {
      window.__VMOTION_STUDIO_EVENT__ = (raw) => {
        const parsed: HostEvent = typeof raw === 'string' ? (JSON.parse(raw) as HostEvent) : raw;
        this.handleHostEvent(parsed);
      };
    }

    if (!this.isNativeHost) {
      this.mockDispatch = createMockHost((event) => this.handleHostEvent(event));
    }
  }

  onEvent(listener: EventListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  call<M extends StudioMethod>(
    method: M,
    params: StudioCommandMap[M]['params'],
  ): Promise<StudioCommandMap[M]['result']> {
    const id = this.nextId++;
    const req: IpcRequest<M> = { id, method, params };

    return new Promise((resolve, reject) => {
      const timer = window.setTimeout(() => {
        if (this.pending.delete(id)) {
          reject(new Error(`IPC timeout for method "${method}" (#${id})`));
        }
      }, 15_000);

      this.pending.set(id, {
        resolve: resolve as (v: unknown) => void,
        reject,
        timer,
      });

      if (this.isNativeHost && window.ipc) {
        window.ipc.postMessage(JSON.stringify(req));
      } else if (this.mockDispatch) {
        this.mockDispatch(req);
      } else {
        window.clearTimeout(timer);
        this.pending.delete(id);
        reject(new Error('No IPC transport available'));
      }
    });
  }

  private handleHostEvent(event: HostEvent): void {
    if (event.type === 'rpc_response') {
      const { id, ok, result, error } = event.payload;
      const entry = this.pending.get(id);
      if (!entry) return;
      this.pending.delete(id);
      window.clearTimeout(entry.timer);
      if (ok) {
        entry.resolve(result);
      } else {
        entry.reject(new Error(error || 'IPC call failed'));
      }
      return;
    }

    for (const listener of this.listeners) {
      listener(event);
    }
  }
}

export const ipcBridge = new StudioIpcBridge();
