import { render } from "./render.js";
const text = decodeURIComponent(location.hash.slice(1));
document.querySelector("#title").innerHTML = "<b>" + text + "</b>";
render();
