import { createMemo, Show } from "solid-js";
import { useQuery } from "@tanstack/solid-query";
import { SolidUplot } from "@dschz/solid-uplot";
import uPlot from "uplot";
import "uplot/dist/uPlot.min.css";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/Card.tsx";
import { ActivityTimeSeriesResponse } from "~/bindings.ts";

import { useAuth } from "~/auth/AuthProvider";

type ActivityChartProps = {
  start: string;
  end: string;
};

export function ActivityChart(props: ActivityChartProps) {
  const auth = useAuth();
  const query = useQuery(() => {
    const { start, end } = props;
    const cid = auth.user()?.cid;
    return {
      queryKey: ["private", cid, "activity-timeseries", start, end],
      enabled: cid !== undefined,
      retry: false,
      queryFn: async ({ signal }): Promise<ActivityTimeSeriesResponse> => {
        const resp = await auth.privateRequest(
          `/v1/activity/timeseries?${new URLSearchParams({ start, end })}`,
          { signal },
        );
        if (!resp.ok) {
          throw new Error(`Failed to load activity stats: ${resp.status}`);
        }
        return resp.json();
      },
      refetchInterval: 60_000,
    };
  });

  const chartData = createMemo(() => {
    const d = auth.user() && query.data;
    if (!d) return null;

    const timestamps = d.observations.map((ts) => new Date(ts).getTime() / 1000);
    return [timestamps, d.activeControllers, d.activeCallsigns, d.activePositions];
  });

  const opts: uPlot.Options = {
    width: 800,
    height: 400,
    series: [
      {},
      {
        label: "Controllers",
        stroke: "rgb(52, 211, 153)",
        width: 2,
        fill: "rgba(52, 211, 153, 0.1)",
      },
      {
        label: "Callsigns",
        stroke: "rgb(59, 130, 246)",
        width: 2,
        fill: "rgba(59, 130, 246, 0.1)",
      },
      {
        label: "Positions",
        stroke: "rgb(249, 115, 22)",
        width: 2,
        fill: "rgba(249, 115, 22, 0.1)",
      },
    ],
    axes: [
      {
        stroke: "rgb(156, 163, 175)",
        grid: { show: false },
      },
      {
        stroke: "rgb(156, 163, 175)",
        grid: { stroke: "rgba(156, 163, 175, 0.2)" },
      },
    ],
  };

  return (
    <Card>
      <CardHeader>
        <CardTitle>Activity</CardTitle>
      </CardHeader>
      <CardContent>
        <Show when={query.isLoading}>
          <p>Loading chart...</p>
        </Show>
        <Show when={query.error}>
          {(err) => <p class="text-destructive">Error: {(err() as Error).message}</p>}
        </Show>
        <Show when={chartData()}>
          {(data) => (
            <div class="h-[400px] w-full">
              <SolidUplot series={opts.series} axes={opts.axes} data={data()} />
            </div>
          )}
        </Show>
      </CardContent>
    </Card>
  );
}
