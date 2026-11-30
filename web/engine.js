import init, { dispatch } from "./pkg/beacon_wasm.js";

const ready = init();
self.addEventListener("message", async ({ data: { id, request } }) => {
  try {
    await ready;
    self.postMessage({ id, result: JSON.parse(dispatch(JSON.stringify(request))) });
  } catch (error) {
    self.postMessage({ id, error: String(error?.message ?? error) });
  }
});
