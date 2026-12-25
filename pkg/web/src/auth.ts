import { client } from "@/api_client/client.gen";
import { useSyncExternalStore } from "react";

// The session's token. It's in localStorage, so it outlasts the page, and all tabs share it.
const KEY = "token";
const listeners = new Set<() => void>();

function getToken() {
  return localStorage.getItem(KEY) ?? undefined;
}

/** Logs in, or without a token, out. */
export function setToken(token?: string) {
  if (token) localStorage.setItem(KEY, token);
  else localStorage.removeItem(KEY);
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  window.addEventListener("storage", listener); // Another tab logged in or out
  return () => {
    listeners.delete(listener);
    window.removeEventListener("storage", listener);
  };
}

/** Undefined when nobody is logged in. */
export function useToken() {
  return useSyncExternalStore(subscribe, getToken, () => undefined);
}

client.setConfig({ auth: getToken });

// The session is over. Unless there's been a new login since this request was made.
client.interceptors.response.use((response, request) => {
  if (response.status === 401 && request.headers.get("authorization") === `Bearer ${getToken()}`) {
    setToken();
  }
  return response;
});
