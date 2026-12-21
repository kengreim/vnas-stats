import { apiUrl } from "~/api";
import { useQuery } from "@tanstack/solid-query";
import type { IronMicResponse } from "@/bindings";

export const REFRESH_MS = 60_000;

export const fetchIronMicStats = async (start: string, end: string): Promise<IronMicResponse> => {
  const url = apiUrl("/v1/callsigns/top");
  url.search = new URLSearchParams({ start, end, byCategory: "true" }).toString();
  const resp = await fetch(url, { credentials: "omit" });
  if (!resp.ok) {
    throw new Error(`Failed to load stats: ${resp.status}`);
  }
  return resp.json();
};

export function useIronMicStatsQuery(start: () => string, end: () => string, live: () => boolean) {
  return useQuery(() => ({
    queryKey: ["iron-mic", start(), end()],
    queryFn: ({ queryKey }) => fetchIronMicStats(queryKey[1], queryKey[2]),
    refetchInterval: live() ? REFRESH_MS : false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    retry: false,
  }));
}

export function useIronMicMonths() {
  return useQuery(() => ({
    queryKey: ["iron-mic-months"],
    queryFn: async ({ signal }): Promise<string[]> => {
      const response = await fetch(apiUrl("/v1/callsigns/months"), { credentials: "omit", signal });
      if (!response.ok) throw new Error("Unable to load available months");
      return response.json();
    },
    staleTime: 300_000,
    refetchInterval: 3600_000,
    retry: false,
  }));
}
