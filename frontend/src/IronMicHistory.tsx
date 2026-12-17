import { useParams } from "@solidjs/router";
import { Show } from "solid-js";
import { Layout } from "./components/layout/Layout";
import App from "./App";

export default function IronMicHistory() {
  const params = useParams<{ year: string; month: string }>();
  return (
    <Show
      when={/^\d{4}$/.test(params.year) && /^(0?[1-9]|1[0-2])$/.test(params.month)}
      fallback={
        <Layout>
          <p class="p-6">Invalid Iron Mic month.</p>
        </Layout>
      }
    >
      <App month={`${params.year}-${params.month.padStart(2, "0")}-01`} />
    </Show>
  );
}
