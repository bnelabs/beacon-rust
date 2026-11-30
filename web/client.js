export function connectEngine() {
  const requests = new Map();
  let worker;
  let requestId = 0;
  let engineError;

  function stop(message) {
    if (engineError) return;
    engineError = new Error(message);
    worker?.terminate();
    for (const { reject } of requests.values()) reject(engineError);
    requests.clear();
  }

  function start() {
    const engine = new Worker(new URL("./engine.js", import.meta.url), { type: "module" });
    engine.onmessage = ({ data: { id, result, error } }) => {
      const pending = requests.get(id);
      if (!pending) return;
      requests.delete(id);
      if (error) pending.reject(new Error(error));
      else pending.resolve(result);
    };
    engine.onerror = () => stop("BEACON could not start its calculation engine. Reload the page to try again.");
    return engine;
  }

  return {
    run(request, transfer = []) {
      if (engineError) return Promise.reject(engineError);
      return new Promise((resolve, reject) => {
        worker ??= start();
        const id = ++requestId;
        requests.set(id, { resolve, reject });
        try { worker.postMessage({ id, request }, transfer); }
        catch (error) { requests.delete(id); reject(error); }
      });
    },
    close: () => stop("The calculation was stopped."),
  };
}
