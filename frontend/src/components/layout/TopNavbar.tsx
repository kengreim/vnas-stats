import { useLocation } from "@solidjs/router";
import { AuthControl } from "~/auth/AuthProvider";

export function TopNavbar() {
  const location = useLocation();
  const rankings = () => location.pathname === "/" || location.pathname.startsWith("/ironmic/");
  return (
    <header class="site-header">
      <div class="site-width">
        <a href="/" class="site-logo">
          <img src="/images/logo.png" alt="vNAS Stats" />
        </a>
        <nav aria-label="Main">
          <a href="/" aria-current={rankings() ? "page" : undefined}>
            Iron Mic
          </a>
          <a
            href="/unwrapped"
            aria-current={location.pathname.startsWith("/unwrapped") ? "page" : undefined}
          >
            Unwrapped
          </a>
        </nav>
        <div class="site-auth">
          <AuthControl />
        </div>
      </div>
    </header>
  );
}
