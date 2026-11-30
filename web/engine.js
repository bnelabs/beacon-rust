import init, { dispatch, render_report } from "./pkg/beacon_wasm.js";

const ready = init();
self.addEventListener("message", async ({ data: { id, request } }) => {
  try {
    await ready;
    if (request.action === "render_report") {
      const result = render_report(request.format, JSON.stringify(request.result));
      self.postMessage({ id, result }, [result.buffer]);
    } else {
      self.postMessage({ id, result: JSON.parse(dispatch(JSON.stringify(request))) });
    }
  } catch (error) {
    self.postMessage({ id, error: String(error?.message ?? error) });
  }
});
