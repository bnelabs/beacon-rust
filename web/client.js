export function connectEngine() {
  const worker = new Worker(new URL("./engine.js", import.meta.url), { type: "module" });
  const requests = new Map();
  let requestId = 0;
  let engineError;

  function stop(message) {
    if (engineError) return;
    engineError = new Error(message);
    worker.terminate();
    for (const { reject } of requests.values()) reject(engineError);
    requests.clear();
  }

  worker.onmessage = ({ data: { id, result, error } }) => {
    const pending = requests.get(id);
    if (!pending) return;
    requests.delete(id);
    if (error) pending.reject(new Error(error));
    else pending.resolve(result);
  };

  worker.onerror = () => stop("BEACON could not start its calculation engine. Reload the page to try again.");

  return {
    run(request, transfer = []) {
      if (engineError) return Promise.reject(engineError);
      return new Promise((resolve, reject) => {
        const id = ++requestId;
        requests.set(id, { resolve, reject });
        worker.postMessage({ id, request }, transfer);
      });
    },
    close: () => stop("The calculation was stopped."),
  };
}
