import {
  createContext,
  createSignal,
  onSettled,
  Show,
  useContext,
  type ParentProps,
} from "solid-js";
import { useQueryClient } from "@tanstack/solid-query";
import { apiUrl, sessionRequest } from "~/api";

type User = { cid: number };

function login() {
  const url = apiUrl("/v1/auth/login");
  const { pathname, search, hash } = window.location;
  if (!pathname.includes("/share/")) url.searchParams.set("returnTo", pathname + search + hash);
  window.location.assign(url);
}

function createAuth() {
  const client = useQueryClient();
  const [user, setUser] = createSignal<User | null>(null);
  const [status, setStatus] = createSignal<
    "checking" | "ready" | "unavailable" | "signingOut" | "logoutFailed"
  >("checking");
  let activeCid: number | undefined;
  let check: AbortController | undefined;
  let signingOut = false;
  let channel: BroadcastChannel | undefined;

  function changeUser(next: User | null) {
    if (activeCid !== next?.cid) {
      client.removeQueries({ queryKey: ["private"] });
      activeCid = next?.cid;
    }
    setUser(next);
    setStatus("ready");
  }

  async function refresh() {
    if (signingOut) return;
    check?.abort();
    const controller = new AbortController();
    check = controller;
    try {
      const response = await sessionRequest("/v1/auth/me", { signal: controller.signal });
      if (response.status === 401) {
        if (!controller.signal.aborted) changeUser(null);
        return;
      }
      if (!response.ok) throw new Error("Session unavailable");
      const account: User = await response.json();
      if (!Number.isSafeInteger(account.cid)) throw new Error("Invalid session");
      if (!controller.signal.aborted) changeUser(account);
    } catch {
      if (controller.signal.aborted) return;
      changeUser(null);
      setStatus("unavailable");
    }
  }

  async function logout() {
    if (signingOut) return;
    signingOut = true;
    check?.abort();
    setStatus("signingOut");
    try {
      const response = await sessionRequest("/v1/auth/logout", { method: "POST" });
      if (!response.ok && response.status !== 401) throw new Error("Sign out failed");
      changeUser(null);
      channel?.postMessage("signed-out");
    } catch {
      setStatus("logoutFailed");
    } finally {
      signingOut = false;
    }
  }

  async function privateRequest(path: `/v1/${string}`, options?: RequestInit) {
    const cid = activeCid;
    const response = await sessionRequest(path, options);
    if (response.status === 401 && cid === activeCid && !options?.signal?.aborted) {
      check?.abort();
      changeUser(null);
    }
    return response;
  }

  onSettled(() => {
    if (import.meta.env.VITE_PUBLIC_ONLY === "true" || location.pathname.includes("/share/"))
      return;
    void refresh();
    const restore = (event: PageTransitionEvent) => {
      if (event.persisted) {
        changeUser(null);
        setStatus("checking");
        void refresh();
      }
    };
    window.addEventListener("focus", refresh);
    window.addEventListener("pageshow", restore);
    if ("BroadcastChannel" in window) {
      channel = new BroadcastChannel("vnas-auth");
      channel.onmessage = () => void refresh();
    }
    return () => {
      check?.abort();
      channel?.close();
      window.removeEventListener("focus", refresh);
      window.removeEventListener("pageshow", restore);
    };
  });

  return { user, status, login, logout, refresh, privateRequest };
}

const Auth = createContext<ReturnType<typeof createAuth>>();

export function AuthProvider(props: ParentProps) {
  const auth = createAuth();
  return <Auth value={auth}>{props.children}</Auth>;
}

export function useAuth() {
  const auth = useContext(Auth);
  if (!auth) throw new Error("AuthProvider is missing");
  return auth;
}

export function RequireAuth(props: ParentProps) {
  const auth = useAuth();
  return (
    <Show keyed when={auth.user()?.cid} fallback={<AuthControl />}>
      {props.children}
    </Show>
  );
}

export function AuthControl() {
  if (import.meta.env.VITE_PUBLIC_ONLY === "true") return null;
  const auth = useAuth();
  const action =
    "cursor-pointer rounded-md bg-primary px-3 py-2 text-primary-foreground hover:bg-primary/85 disabled:opacity-60";
  return (
    <div
      class="flex shrink-0 flex-col items-end gap-1 text-xs sm:flex-row sm:items-center sm:gap-3 sm:text-sm"
      aria-live="polite"
    >
      <Show when={auth.status() !== "checking"} fallback="Checking…">
        <Show
          when={auth.status() !== "unavailable"}
          fallback={
            <button class={action} onClick={auth.refresh} title="Unable to check your session">
              Retry sign-in
            </button>
          }
        >
          <Show
            when={auth.user()}
            fallback={
              <button class={action} onClick={auth.login} aria-label="Sign in with VATSIM">
                Sign in<span class="hidden sm:inline"> with VATSIM</span>
              </button>
            }
          >
            {(account) => (
              <>
                <span class="font-mono">CID {account().cid}</span>
                <button
                  class="cursor-pointer font-semibold hover:underline"
                  disabled={auth.status() === "signingOut"}
                  onClick={auth.logout}
                >
                  {auth.status() === "logoutFailed" ? "Retry sign out" : "Sign out"}
                </button>
              </>
            )}
          </Show>
        </Show>
      </Show>
    </div>
  );
}
