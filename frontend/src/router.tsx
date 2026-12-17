import { SharedPage } from "./unwrapped/Sharing";
import { Unwrapped } from "./unwrapped/Unwrapped";
import { createRouter } from "@solidjs/router";
import { Privacy } from "./components/Privacy";
import App from "./App";
import IronMicHistory from "./IronMicHistory";

export const Router = createRouter({
  routes: [
    { path: "/", component: () => <App /> },
    { path: "/ironmic/:year/:month", component: IronMicHistory },
    { path: "/unwrapped", component: () => <Unwrapped /> },
    { path: "/unwrapped/:year", component: () => <Unwrapped /> },
    { path: "/unwrapped/:year/artccs/:id", component: () => <Unwrapped /> },
    { path: "/unwrapped/:year/me", component: () => <Unwrapped personal /> },
    { path: "/unwrapped/:year/share/:token", component: SharedPage },
    { path: "/privacy", component: Privacy },
  ],
});
