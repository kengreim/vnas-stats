const base =
  import.meta.env.VITE_API_BASE_URL ??
  (import.meta.env.PROD ? "https://api.vnas-stats.com" : "http://localhost:8080");

export function apiUrl(path: `/v1/${string}`) {
  return new URL(base.replace(/\/$/, "") + path, window.location.origin);
}

export function sessionRequest(path: `/v1/${string}`, options: RequestInit = {}) {
  return fetch(apiUrl(path), {
    ...options,
    credentials: "include",
    cache: "no-store",
    redirect: "error",
  });
}
