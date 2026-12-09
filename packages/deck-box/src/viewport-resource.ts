/** A renderer's lifetime follows visibility, including queued and in-flight loads. */
export type ViewportResource<T> = {
  setVisible: (visible: boolean) => void;
  current: () => T | undefined;
  dispose: () => void;
};

let loading: Promise<void> = Promise.resolve();

/** Prepare viewport-bounded resources while invalidating work that leaves the viewport. */
export function createViewportResource<
  T extends { dispose: () => void },
>(options: {
  load: (signal: AbortSignal) => Promise<T>;
  onLoading: () => void;
  onReady: (resource: T) => void;
  onError: (error: unknown) => void;
  /** When true, start loading immediately instead of waiting in the global single-file queue. */
  parallel?: boolean;
}): ViewportResource<T> {
  let visible = false;
  let disposed = false;
  let pending: AbortController | undefined;
  let resource: T | undefined;

  function release(): void {
    pending?.abort();
    pending = undefined;
    const previous = resource;
    resource = undefined;
    previous?.dispose();
  }

  return {
    current: () => resource,
    setVisible(next) {
      if (disposed || next === visible) return;
      visible = next;
      release();
      if (!next) return;
      options.onLoading();
      const request = new AbortController();
      pending = request;
      const run = async (): Promise<void> => {
        if (request.signal.aborted) return;
        try {
          const result = await options.load(request.signal);
          if (request.signal.aborted) {
            result.dispose();
            return;
          }
          resource = result;
          options.onReady(result);
        } catch (error: unknown) {
          if (!request.signal.aborted) options.onError(error);
        }
      };
      if (options.parallel) {
        void run();
      } else {
        loading = loading.then(run);
      }
    },
    dispose() {
      disposed = true;
      visible = false;
      release();
    },
  };
}
