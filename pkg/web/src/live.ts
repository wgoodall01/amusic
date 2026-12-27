// Server-sent events: what the server says as it happens.

/** The server says something at least every 15 seconds, even if it's nothing. */
const SILENCE = 40_000;

type Connect<T> = (options: {
  signal: AbortSignal;
  sseMaxRetryAttempts: number;
  onSseEvent: () => void;
}) => Promise<{ stream: AsyncIterable<T> }>;

/**
 * Hears everything, one after the other, until it's told to stop. If the connection ends, or `hear` fails,
 * it calls `lost` and connects again. What the server said meanwhile is gone.
 */
export async function follow<T>(props: {
  connect: Connect<T>;
  hear: (item: T) => void | Promise<void>;
  lost: () => void;
  stop: AbortSignal;
}) {
  while (!props.stop.aborted) {
    try {
      await listen(props.connect, props.hear, props.stop);
    } catch {
      // It's the same to us as if the connection had ended
    }
    if (props.stop.aborted) return;
    props.lost();
    await new Promise((done) => setTimeout(done, 1000));
  }
}

/** Until the connection ends, or seems dead: a device that slept may not notice that by itself. */
async function listen<T>(
  connect: Connect<T>,
  hear: (item: T) => void | Promise<void>,
  stop: AbortSignal
) {
  const hangUp = new AbortController();
  let last = Date.now();
  const check = () => {
    if (Date.now() - last > SILENCE) hangUp.abort();
  };
  const timer = setInterval(check, 5000);
  document.addEventListener("visibilitychange", check);
  try {
    const { stream } = await connect({
      signal: AbortSignal.any([stop, hangUp.signal]),
      sseMaxRetryAttempts: 1,
      onSseEvent: () => (last = Date.now()),
    });
    for await (const item of stream) await hear(item);
  } finally {
    clearInterval(timer);
    document.removeEventListener("visibilitychange", check);
  }
}
