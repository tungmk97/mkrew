import { createServerFn } from "@tanstack/react-start";
import { exec } from "node:child_process";

export const ping = createServerFn({ method: "POST" })
  .inputValidator((d: { host: string }) => d)
  .handler(async ({ data }) => {
    exec(`ping -c 1 ${data.host}`);
  });
