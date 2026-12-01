export async function providerBytes(url, { accept, headers = {}, limit = 512 * 1024, signal } = {}) {
  const controller = new AbortController();
  signal?.throwIfAborted();
  const abort = () => controller.abort();
  signal?.addEventListener("abort", abort, { once: true });
  const timeout = setTimeout(() => controller.abort(), 12_000);
  try {
    const response = await fetch(url, {
      headers: accept ? { ...headers, Accept: accept } : headers,
      credentials: "omit",
      redirect: "error",
      referrerPolicy: "no-referrer",
      cache: "no-store",
      signal: controller.signal,
    });
    if (!response.ok) {
      const error = new Error("Source returned HTTP " + response.status + ".");
      error.status = response.status;
      throw error;
    }
    return await responseBytes(response, limit);
  } catch (error) {
    if (error.name === "AbortError" || error.name === "TypeError") {
      throw new Error("The source could not be reached. Saved records remain available.");
    }
    throw error;
  } finally {
    clearTimeout(timeout);
    signal?.removeEventListener("abort", abort);
  }
}

export async function responseBytes(response, limit) {
  if (!response.body) throw new Error("The source returned an empty response.");
  const reader = response.body.getReader();
  const parts = [];
  let length = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    length += value.length;
    if (length > limit) {
      await reader.cancel();
      throw new Error("The response exceeds the size limit.");
    }
    parts.push(value);
  }
  const bytes = new Uint8Array(length);
  let offset = 0;
  for (const part of parts) { bytes.set(part, offset); offset += part.length; }
  return bytes;
}
