import { AuthControl } from "~/auth/AuthProvider";
import { DiscordIcon } from "~/components/icons/DiscordIcon";
import { GithubIcon } from "~/components/icons/GithubIcon";

export const TopNavbar = () => (
  <header class="fixed inset-x-0 top-0 z-50 w-full border-b bg-secondary px-4 backdrop-blur **:no-underline md:px-12">
    <nav
      aria-label="Main"
      class="container mx-auto flex h-16 max-w-screen-2xl items-center gap-3 md:gap-6"
    >
      <a href="/" class="shrink-0">
        <img class="w-24 sm:w-40 lg:w-48" src="/images/logo.png" alt="vNAS Stats" />
      </a>
      <div class="flex flex-col items-start gap-1 sm:flex-row sm:items-center sm:gap-5">
        <a
          href="/unwrapped"
          class="text-xs font-bold text-emerald-800 hover:text-emerald-950 md:text-base"
        >
          Unwrapped
        </a>
        <a
          href="/ironmic/2026/1"
          class="text-xs font-bold text-muted-foreground transition-colors hover:text-primary md:text-base"
        >
          <span class="lg:hidden">Jan 2026</span>
          <span class="hidden lg:inline">January 2026 Iron Mic</span>
        </a>
      </div>
      <div class="ml-auto flex items-center gap-6">
        <div class="hidden lg:block">
          <FullNav />
        </div>
        <AuthControl />
      </div>
    </nav>
  </header>
);

const FullNav = () => {
  return (
    <div class="flex items-center gap-3">
      <a
        href="https://discord.gg/NaFQePmdXg"
        target="_blank"
        rel="noreferrer"
        aria-label="Join the community on Discord"
        class="text-foreground transition hover:text-primary"
      >
        <DiscordIcon class="h-6 w-6 fill-primary/50 transition-colors hover:fill-primary" />
      </a>
      <a
        href="https://github.com/kengreim/vnas-stats"
        target="_blank"
        rel="noreferrer"
        aria-label="View the project on GitHub"
        class="text-foreground transition hover:text-primary"
      >
        <GithubIcon class="h-6 w-6 fill-primary/50 transition-colors hover:fill-primary" />
      </a>
      <a href="https://vnas.vatsim.net" target="_blank" rel="noreferrer">
        <img
          src="/images/vnas_logo_512x512.png"
          class="h-6 w-6 opacity-50 transition-opacity hover:opacity-100"
          alt="vNAS logo"
        />
      </a>
    </div>
  );
};
