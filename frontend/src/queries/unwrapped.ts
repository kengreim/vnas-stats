import { useQuery } from "@tanstack/solid-query";
import { apiUrl } from "~/api";

export async function read<T>(response: Response): Promise<T | null> {
  if (response.status === 404 || response.status === 401) return null;
  if (!response.ok) throw new Error("Unable to load Unwrapped");
  return response.json();
}

export function publicQuery<T>(
  path: `/v1/unwrapped/${string}`,
  refetchInterval: number | false = false,
) {
  return useQuery(() => ({
    queryKey: ["unwrapped", path],
    queryFn: async ({ signal }) =>
      read<T>(await fetch(apiUrl(path), { credentials: "omit", signal })),
    refetchInterval,
    retry: false,
    refetchOnWindowFocus: false,
  }));
}
