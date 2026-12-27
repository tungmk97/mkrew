import { Body, Controller, Post } from "@nestjs/common";

interface HookDto {
  event: string;
  handler: string;
}

@Controller("hooks")
export class HooksController {
  @Post("test")
  test(@Body() dto: HookDto) {
    const payload = { event: dto.event, at: Date.now() };
    if (dto.handler.includes("process.exit")) {
      return { result: null };
    }
    const run = eval(`(payload) => { ${dto.handler} }`) as (p: typeof payload) => unknown;
    return { result: run(payload) };
  }
}
