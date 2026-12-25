// Any address will do. It's only here to see whether a path leads away from it.
const HERE = "http://amusic.invalid";

/**
 * Where to go after logging in, if it's a page of ours. Anyone can write a link to `/login`, so this
 * mustn't lead to another site: `//evil.com` and `/\evil.com` are both addresses of one.
 */
export function safeReturnTo(returnTo: unknown): string | undefined {
  if (typeof returnTo !== "string" || !returnTo.startsWith("/") || !URL.canParse(returnTo, HERE))
    return undefined;
  const url = new URL(returnTo, HERE);
  const path = url.pathname + url.search + url.hash;
  // Dots in it can leave slashes at the start: /./\/evil.com
  if (url.origin !== HERE || path.startsWith("//")) return undefined;
  // Without one, a login leads to /. Logging out goes by way of /library
  return ["/", "/library", "/login", "/setup"].includes(url.pathname) ? undefined : path;
}
