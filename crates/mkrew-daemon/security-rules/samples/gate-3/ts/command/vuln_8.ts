import express, { Request, Response } from "express";
import { exec } from "node:child_process";

export const reports = express.Router();

reports.get("/reports/:id/pdf", (req: Request, res: Response) => {
  const id = Number(req.params.id);
  const title = String(req.query.title ?? "report");
  if (!Number.isInteger(id)) {
    return res.sendStatus(400);
  }
  const command = ["pandoc", `/srv/reports/${id}.md`, `--metadata title="${title}"`, "-o", `/tmp/${id}.pdf`];
  exec(command.join(" "), (error) => {
    if (error) {
      return res.sendStatus(500);
    }
    res.download(`/tmp/${id}.pdf`);
  });
});
