import type { ComponentProps } from "@solidjs/web";
import { ParentComponent, omit } from "solid-js";
import { cn } from "~/libs/cn.ts";

export const Prose: ParentComponent<ComponentProps<"div">> = (props) => {
  const others = omit(props, "class", "children");
  return (
    <div class={cn("prose", props.class)} {...others}>
      {props.children}
    </div>
  );
};
