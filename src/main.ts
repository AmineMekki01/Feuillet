import { mount } from "svelte";
import "@fontsource-variable/instrument-sans/wght.css";
import "@fontsource/instrument-serif/400.css";
import "./app.css";
import App from "./App.svelte";
import { language } from "./lib/i18n.svelte";

document.documentElement.lang = language.current;

mount(App, { target: document.getElementById("app")! });
