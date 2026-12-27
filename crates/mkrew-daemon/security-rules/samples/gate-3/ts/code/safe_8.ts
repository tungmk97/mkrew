import { BadRequestException, Body, Controller, Post } from "@nestjs/common";

type Handler = (event: string) => { queued: boolean; event: string };

@Controller("hooks")
export class HooksController {
  private readonly handlers = new Map<string, Handler>([
    ["email", (event) => ({ queued: true, event })],
    ["noop", (event) => ({ queued: false, event })],
  ]);

  @Post("test")
  test(@Body("handler") name: string, @Body("event") event: string) {
    const handler = this.handlers.get(name);
    if (!handler) {
      throw new BadRequestException("unknown handler");
    }
    return handler(String(event));
  }
}
