import { mount } from "./mount.js";
const params = new URLSearchParams(location.search);
document.querySelector("#title").textContent = params.get("title");
mount();
