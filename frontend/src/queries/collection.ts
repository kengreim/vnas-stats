import { useQuery } from "@tanstack/solid-query";
import { apiUrl } from "~/api";

export type Status = {
  asOf: string;
  state: "current" | "empty" | "reconciling" | "pollDelayed" | "processingDelayed" | "catchingUp";
  lastPoll: string | null;
  lastProcessed: string | null;
  lastUpdate: string | null;
  pending: number;
  activeSessions: number;
};

type Interval = { start: string; end: string };

export type Day = {
  day: string;
  checks: number;
  updates: number;
  gaps: number;
  longestSeconds: number | null;
};

export type History = {
  asOf: string;
  firstPoll: string | null;
  lastPoll: string | null;
  checks: number;
  updates: number;
  controllerSessions: number;
  callsignSessions: number;
  positionSessions: number;
  gapSeconds: number;
  gapCount: number;
  longestSeconds: number | null;
  restored: number;
  days: Day[];
  recentGaps: (Interval & { seconds: number })[];
  recoveries: (Interval & {
    restored: number | null;
    longestSeconds: number | null;
    outcome: "pending" | "ok" | "warning" | "critical";
  })[];
};

function useSnapshot<T>(
  name: "status" | "history",
  refetchInterval: number,
  enabled: () => boolean = () => true,
) {
  return useQuery(() => ({
    queryKey: ["collection", name],
    queryFn: async ({ signal }): Promise<T> => {
      const response = await fetch(apiUrl(`/v1/collection/${name}`), {
        credentials: "omit",
        signal,
      });
      if (!response.ok) throw new Error("Collection statistics unavailable");
      return response.json();
    },
    enabled: enabled(),
    refetchInterval,
    retry: false,
  }));
}

export const useCollectionStatus = (enabled?: () => boolean) =>
  useSnapshot<Status>("status", 15_000, enabled);
export const useCollectionHistory = () => useSnapshot<History>("history", 600_000);
