// Vite-only fixture for the private view contract before individual recaps ship.
import { render } from "@solidjs/web";
import { QueryClient, QueryClientProvider } from "@tanstack/solid-query";
import { AuthProvider, RequireAuth, useAuth } from "../src/auth/AuthProvider";
import { createSignal } from "solid-js";

const client = new QueryClient();
const privateKey = ["private", 1234567, "recap"];
const publicKey = ["iron-mic"];

function Probe() {
  const auth = useAuth();
  const [cached, setCached] = createSignal("");
  return (
    <>
      <RequireAuth>
        <p>Controller {auth.user()?.cid}</p>
        <input aria-label="Draft" />
        <button
          onClick={() => {
            client.setQueryData(privateKey, "personal");
            client.setQueryData(publicKey, "rankings");
          }}
        >
          Cache reports
        </button>
        <button onClick={() => auth.privateRequest("/v1/unwrapped/2026/me")}>Read recap</button>
      </RequireAuth>
      <button
        onClick={() =>
          setCached(
            [client.getQueryData(privateKey), client.getQueryData(publicKey)]
              .filter(Boolean)
              .join(" "),
          )
        }
      >
        Inspect cache
      </button>
      <output>{cached()}</output>
    </>
  );
}

render(
  () => (
    <QueryClientProvider client={client}>
      <AuthProvider>
        <Probe />
      </AuthProvider>
    </QueryClientProvider>
  ),
  document.getElementById("root")!,
);
