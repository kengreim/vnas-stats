import { createSignal, createEffect, Show, type ParentProps } from "solid-js";
import { makePoster } from "./poster";
import { summaryText, type Summary } from "./summary";

type Image = { file: File; url: string };

export function ShareCard(props: ParentProps<{ card: Summary; suffix?: string }>) {
  const [image, setImage] = createSignal<Image | null>(null);
  const [message, setMessage] = createSignal("");
  const [failed, setFailed] = createSignal(false);
  const description = () => summaryText(props.card);
  const supportsCopy =
    !!navigator.clipboard?.write &&
    typeof ClipboardItem !== "undefined" &&
    (ClipboardItem.supports?.("image/png") ?? true);

  // The parent keys this component by summary. Prepare the PNG before the click so
  // clipboard.write can run within the browser's user activation window.
  createEffect(
    () => ({ card: props.card, suffix: props.suffix }),
    ({ card, suffix }) => {
      let disposed = false;
      let url: string | undefined;
      makePoster(card)
        .then((blob) => {
          if (disposed) return;
          const filename = `vnas-unwrapped-${card.year}-${card.subject.toLowerCase().replace(/ /g, "-")}${suffix ? "-" + suffix.toLowerCase().replace(/ /g, "-") : ""}.png`;
          const file = new File([blob], filename, { type: "image/png" });
          url = URL.createObjectURL(file);
          setImage({ file, url });
        })
        .catch(() => {
          if (!disposed) setFailed(true);
        });
      return () => {
        disposed = true;
        if (url) URL.revokeObjectURL(url);
      };
    },
  );

  async function copy(file: File) {
    try {
      await navigator.clipboard.write([new ClipboardItem({ "image/png": file })]);
      setMessage("Image copied. Paste it into Discord or another chat.");
    } catch {
      setMessage("Couldn’t copy the image. Save the PNG and attach it instead.");
    }
  }

  async function share(file: File) {
    try {
      await navigator.share({ files: [file] });
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError"))
        setMessage("Couldn’t share the image. Try Save PNG.");
    }
  }

  const button =
    "inline-flex min-h-12 cursor-pointer items-center justify-center gap-2 rounded-xl border border-slate-300 bg-white px-4 font-semibold text-slate-800 hover:bg-slate-100";
  return (
    <div class="uw-split grid items-center gap-x-12 gap-y-4 md:grid-cols-2 md:gap-y-5">
      <div class="md:col-start-1">{props.children}</div>
      <div class="mx-auto aspect-[4/5] w-full max-w-[420px] overflow-hidden rounded-2xl bg-[#082a30] shadow-xl md:col-start-2 md:row-span-2 md:row-start-1">
        <Show
          when={image()}
          fallback={
            <div class="grid h-full place-content-center p-6 text-white">
              <Show when={failed()} fallback="Preparing image…">
                <p>Image unavailable. You can still share these stats as text.</p>
                <p class="mt-4 whitespace-pre-line">{description()}</p>
              </Show>
            </div>
          }
        >
          {(ready) => <img src={ready().url} alt={description()} width="1080" height="1350" />}
        </Show>
      </div>
      <div class="self-start md:col-start-1">
        <Show when={image()}>
          {(ready) => (
            <>
              <div class="flex flex-wrap gap-2">
                <Show when={supportsCopy}>
                  <button
                    class="inline-flex min-h-12 flex-1 cursor-pointer items-center justify-center gap-2 rounded-xl bg-[#09604c] px-4 font-semibold whitespace-nowrap text-white hover:bg-[#084c40]"
                    onClick={() => copy(ready().file)}
                  >
                    <svg
                      aria-hidden="true"
                      width="19"
                      height="19"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="2"
                    >
                      <rect x="8" y="8" width="13" height="13" rx="2" />
                      <path d="M16 5V4a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h1" />
                    </svg>
                    Copy image
                  </button>
                </Show>
                <a href={ready().url} download={ready().file.name} class={button}>
                  Save PNG
                </a>
                <Show
                  when={
                    typeof navigator.share === "function" &&
                    navigator.canShare?.({ files: [ready().file] })
                  }
                >
                  <button class={button} onClick={() => share(ready().file)}>
                    Share
                  </button>
                </Show>
              </div>
              <p class="mt-3 text-sm text-slate-600" role="status">
                {message() ||
                  (supportsCopy
                    ? "Copy and paste directly into chat, or save the image."
                    : "Save the image to attach it in chat. Clipboard access is unavailable.")}
              </p>
            </>
          )}
        </Show>
        <details class="mt-4 text-sm text-slate-600">
          <summary class="cursor-pointer font-semibold">Text version</summary>
          <p class="mt-2 whitespace-pre-line select-all">{description()}</p>
        </details>
      </div>
    </div>
  );
}
