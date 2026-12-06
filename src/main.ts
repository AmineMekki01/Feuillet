import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";
import { language } from "./lib/i18n.svelte";

document.documentElement.lang = language.current;

mount(App, { target: document.getElementById("app")! });
