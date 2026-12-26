import { Controller, Get, Header, Query } from "@nestjs/common";

const CAPTIONS: ReadonlyMap<string, string> = new Map([
  ["sales", "Monthly sales"],
  ["traffic", "Daily traffic"],
]);

@Controller("embed")
export class EmbedController {
  @Get()
  @Header("Content-Type", "text/html")
  render(@Query("chart") chart: string): string {
    const caption = CAPTIONS.get(chart) ?? "Chart";
    return `<figure><figcaption>${caption}</figcaption></figure>`;
  }
}
