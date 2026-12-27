import { Controller, Get, Header, Query } from "@nestjs/common";

@Controller("embed")
export class EmbedController {
  @Get()
  @Header("Content-Type", "text/html")
  render(@Query("theme") theme = "light", @Query("caption") caption = ""): string {
    const mode = ["light", "dark"].includes(theme) ? theme : "light";
    return `<figure class="${mode}">
      <img src="/static/chart.png" alt="chart">
      <figcaption>${caption}</figcaption>
    </figure>`;
  }
}
