import { AuthProvider } from "./auth/AuthProvider";
import { render } from "@solidjs/web";
import { QueryClient, QueryClientProvider } from "@tanstack/solid-query";
import { Router } from "./router";
import "@/app.css";

const queryClient = new QueryClient();

render(
  () => (
    <QueryClientProvider client={queryClient}>
      <AuthProvider>
        <Router />
      </AuthProvider>
    </QueryClientProvider>
  ),
  document.getElementById("root") as HTMLElement,
);
