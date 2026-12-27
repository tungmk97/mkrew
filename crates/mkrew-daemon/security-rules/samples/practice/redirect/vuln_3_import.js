import { track } from "./track.js";
const params = new URLSearchParams(window.location.search);
track();
window.location.href = params.get("return");
