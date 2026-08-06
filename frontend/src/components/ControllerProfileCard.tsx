import { For } from "solid-js";
import type { ActiveControllerProfileDto, UserRating } from "@/bindings";

const LINK_REGEX =
  /https?:\/\/[^\s]+|(?:[a-zA-Z0-9-]+\.)+[a-zA-Z]{2,}(?:\/[^\s]*)?/g;
const HAS_PROTOCOL = /^https?:\/\//;

function linkify(text: string): (string | { url: string; label: string })[] {
  const parts: (string | { url: string; label: string })[] = [];
  let lastIndex = 0;
  for (const match of text.matchAll(LINK_REGEX)) {
    const label = match[0];
    const index = match.index ?? 0;
    if (index > lastIndex) parts.push(text.slice(lastIndex, index));
    parts.push({ url: HAS_PROTOCOL.test(label) ? label : `https://${label}`, label });
    lastIndex = index + label.length;
  }
  if (lastIndex < text.length) parts.push(text.slice(lastIndex));
  return parts;
}

const RATING_LABELS: Record<UserRating, string> = {
  Observer: "OBS",
  Student1: "S1",
  Student2: "S2",
  Student3: "S3",
  Controller1: "C1",
  Controller2: "C2",
  Controller3: "C3",
  Instructor1: "I1",
  Instructor2: "I2",
  Instructor3: "I3",
  Supervisor: "SUP",
  Administrator: "ADM",
};

export function ControllerProfileCard(props: { profile: ActiveControllerProfileDto }) {
  return (
    <div class="flex flex-col gap-1">
      <div class="flex items-baseline justify-between gap-2">
        <span class="font-semibold">{props.profile.name}</span>
        <span class="text-xs text-muted-foreground">
          {RATING_LABELS[props.profile.rating]}
        </span>
      </div>
      <div class="text-xs text-muted-foreground">CID {props.profile.cid}</div>
      <p class="mt-1 text-sm whitespace-pre-line">
        {props.profile.controllerInfo.trim().length > 0 ? (
          <For each={linkify(props.profile.controllerInfo)}>
            {(part) =>
              typeof part === "string" ? (
                part
              ) : (
                <a
                  href={part.url}
                  target="_blank"
                  rel="noreferrer"
                  class="underline hover:text-foreground"
                >
                  {part.label}
                </a>
              )
            }
          </For>
        ) : (
          "No remarks"
        )}
      </p>
    </div>
  );
}
