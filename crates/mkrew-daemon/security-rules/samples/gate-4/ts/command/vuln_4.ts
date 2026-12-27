import express, { Request, Response } from "express";
import { spawn } from "node:child_process";

export const router = express.Router();

router.get("/diagnostics/dns", (req: Request, res: Response) => {
  const domain = String(req.query.domain ?? "");
  const child = spawn("sh", ["-c", "dig +short " + domain]);
  let output = "";
  child.stdout.on("data", (chunk: Buffer) => {
    output += chunk.toString();
  });
  child.on("close", (code) => {
    res.json({ code, records: output.split("\n").filter(Boolean) });
  });
});
