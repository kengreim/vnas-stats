import { AboutData } from "./about/AboutData";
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
    {
      path: [
        "/unwrapped",
        "/unwrapped/:year",
        "/unwrapped/:year/artccs/:id",
        "/unwrapped/:year/me",
      ],
      component: Unwrapped,
    },
    { path: "/unwrapped/:year/share/:token", component: SharedPage },
    { path: ["/about", "/collection"], component: AboutData },
    { path: "/privacy", component: Privacy },
  ],
});
