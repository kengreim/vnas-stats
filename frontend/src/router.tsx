import { createRouter } from "@solidjs/router";
import { Privacy } from "./components/Privacy";
import App from "./App";
import IronMicHistory from "./IronMicHistory";

export const Router = createRouter({
  routes: [
    { path: "/", component: () => <App /> },
    { path: "/ironmic/:year/:month", component: IronMicHistory },
    { path: "/privacy", component: Privacy },
  ],
});
