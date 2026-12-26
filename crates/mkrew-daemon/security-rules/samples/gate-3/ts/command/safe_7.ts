import { BadRequestException, Controller, Get, Query } from "@nestjs/common";
import { spawn } from "child_process";

const SERVICES = new Set(["nginx", "postgresql", "redis"]);

@Controller("services")
export class ServicesController {
  @Get("logs")
  logs(@Query("unit") unit: string): Promise<string> {
    if (!SERVICES.has(unit)) {
      throw new BadRequestException("unknown unit");
    }
    return new Promise((resolve, reject) => {
      const child = spawn("journalctl", ["-u", unit, "-n", "50", "--no-pager"]);
      let out = "";
      child.stdout.on("data", (data: Buffer) => (out += data.toString()));
      child.on("error", reject);
      child.on("close", () => resolve(out));
    });
  }
}
