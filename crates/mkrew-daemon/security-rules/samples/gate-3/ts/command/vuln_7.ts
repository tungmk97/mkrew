import { Body, Controller, Logger, Post } from "@nestjs/common";
import { exec } from "child_process";
import { promisify } from "util";

const execAsync = promisify(exec);

@Controller("diagnostics")
export class DiagnosticsController {
  private readonly logger = new Logger(DiagnosticsController.name);

  @Post("trace")
  async trace(@Body("target") target: string) {
    if (!/^[a-z0-9.-]+$/i.test(target)) {
      this.logger.warn(`unusual trace target: ${target}`);
    }
    const { stdout } = await execAsync(`traceroute -m 15 ${target}`);
    return { hops: stdout.split("\n") };
  }
}
