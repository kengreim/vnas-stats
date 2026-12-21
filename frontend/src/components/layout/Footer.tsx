import { GithubIcon } from "~/components/icons/GithubIcon.tsx";
import { DiscordIcon } from "~/components/icons/DiscordIcon.tsx";

export const Footer = () => {
  const year = new Date().getUTCFullYear();

  return (
    <footer class="site-footer">
      <div class="site-width flex flex-wrap items-center justify-between gap-4">
        <div class="flex flex-wrap items-center gap-4">
          <span>vNAS Stats © {year}</span>
          <a href="/about" class="hover:underline">
            About the data
          </a>
          <a href="/privacy" class="transition-colors hover:text-primary">
            Privacy Policy
          </a>
        </div>
        <div class="flex items-center gap-3">
          <a
            href="https://discord.gg/NaFQePmdXg"
            target="_blank"
            rel="noreferrer"
            aria-label="Join the community on Discord"
            class="text-foreground transition hover:text-primary"
          >
            <DiscordIcon class="fill-primary/50 transition-colors hover:fill-primary" />
          </a>
          <a
            href="https://github.com/kengreim/vnas-stats"
            target="_blank"
            rel="noreferrer"
            aria-label="View the project on GitHub"
            class="text-foreground transition hover:text-primary"
          >
            <GithubIcon class="fill-primary/50 transition-colors hover:fill-primary" />
          </a>
          <a href="https://vnas.vatsim.net">
            <img
              src="/images/vnas_logo_512x512.png"
              class="w-5 opacity-50 transition-opacity hover:opacity-100"
              alt="vNAS logo"
            />
          </a>
        </div>
      </div>
    </footer>
  );
};
