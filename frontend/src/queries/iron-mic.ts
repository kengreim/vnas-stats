import { apiUrl } from "~/api";
import { useQuery } from "@tanstack/solid-query";
import { IronMicResponse } from "@/bindings";

const DEFAULT_REFETCH_INTERVAL = 60_000;

export const fetchIronMicStats = async (start: string, end: string): Promise<IronMicResponse> => {
  const url = apiUrl("/v1/callsigns/top");
  url.search = new URLSearchParams({ start, end }).toString();
  const resp = await fetch(url, { credentials: "omit" });
  if (!resp.ok) {
    throw new Error(`Failed to load stats: ${resp.status}`);
  }
  return resp.json();
};

export function useIronMicStatsQuery(
  start: () => string,
  end: () => string,
  options?: { refetchInterval?: number | false },
) {
  const interval = options?.refetchInterval ?? DEFAULT_REFETCH_INTERVAL;
  return useQuery(() => ({
    queryKey: ["iron-mic", start(), end()],
    queryFn: ({ queryKey }) => fetchIronMicStats(queryKey[1], queryKey[2]),
    refetchInterval: interval,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    retry: false,
  }));
}
