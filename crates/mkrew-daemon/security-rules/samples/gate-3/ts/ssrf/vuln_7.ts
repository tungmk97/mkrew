import { HttpService } from "@nestjs/axios";
import { Body, Controller, Logger, Post } from "@nestjs/common";
import { firstValueFrom } from "rxjs";

@Controller("imports")
export class ImportsController {
  private readonly logger = new Logger(ImportsController.name);

  constructor(private readonly http: HttpService) {}

  @Post()
  async importFrom(@Body("source") source: string) {
    if (!source.startsWith("https://")) {
      this.logger.warn(`insecure import source ${source}`);
    }
    const { data } = await firstValueFrom(this.http.get<unknown[]>(source));
    return { count: Array.isArray(data) ? data.length : 0 };
  }
}
