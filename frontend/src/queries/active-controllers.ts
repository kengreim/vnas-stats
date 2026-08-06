import { useQuery } from "@tanstack/solid-query";
import { ActiveControllerProfileDto } from "@/bindings";

const DEFAULT_REFETCH_INTERVAL = 60_000;
const DEFAULT_API_BASE_URL = "http://localhost:8080";

const getActiveControllersApiUrl = () => {
  const apiBase = import.meta.env.VITE_API_BASE_URL ?? DEFAULT_API_BASE_URL;
  const base = apiBase.replace(/\/$/, "");

  return `${base}/v1/controllers/active`;
};

export const fetchActiveControllers = async (
  callsigns: string[],
): Promise<ActiveControllerProfileDto[]> => {
  const resp = await fetch(getActiveControllersApiUrl(), {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ callsigns }),
  });
  if (!resp.ok) {
    throw new Error(`Failed to load active controllers: ${resp.status}`);
  }
  return resp.json();
};

export function useActiveControllersQuery(
  callsigns: () => string[],
  options?: { refetchInterval?: number | false },
) {
  const interval = options?.refetchInterval ?? DEFAULT_REFETCH_INTERVAL;
  return useQuery(() => ({
    queryKey: ["active-controllers", callsigns()],
    queryFn: () => fetchActiveControllers(callsigns()),
    enabled: callsigns().length > 0,
    refetchInterval: interval,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    retry: false,
  }));
}

export function buildActiveControllerLookup(
  profiles: ActiveControllerProfileDto[],
): Record<string, ActiveControllerProfileDto[]> {
  const lookup: Record<string, ActiveControllerProfileDto[]> = {};
  for (const profile of profiles) {
    const key = profile.callsign.toUpperCase();
    (lookup[key] ??= []).push(profile);
  }
  return lookup;
}
