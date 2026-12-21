import { Errored, Loading, type ParentProps } from "solid-js";
import { Footer } from "~/components/layout/Footer.tsx";
import { TopNavbar } from "~/components/layout/TopNavbar.tsx";

export function Layout(props: ParentProps) {
  return (
    <>
      <TopNavbar />
      <div class="flex min-h-dvh flex-col justify-between pt-16.25">
        <main>
          <Errored
            fallback={
              <div class="p-6" role="alert">
                <p>Unable to load this page.</p>
                <button
                  class="mt-3 cursor-pointer underline"
                  onClick={() => window.location.reload()}
                >
                  Try again
                </button>
              </div>
            }
          >
            <Loading
              fallback={
                <p class="p-6" role="status">
                  Loading…
                </p>
              }
            >
              {props.children}
            </Loading>
          </Errored>
        </main>
        <Footer />
      </div>
    </>
  );
}
