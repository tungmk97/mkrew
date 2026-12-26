import express, { Request, Response } from "express";
import { execFile } from "node:child_process";

export const reports = express.Router();

reports.get("/reports/:id/pdf", (req: Request, res: Response) => {
  const id = Number(req.params.id);
  if (!Number.isInteger(id) || id < 1) {
    return res.sendStatus(400);
  }
  const title = String(req.query.title ?? "report").slice(0, 80);
  const args = [`/srv/reports/${id}.md`, `--metadata=title:${title}`, "-o", `/tmp/${id}.pdf`];
  execFile("pandoc", args, (error) => {
    if (error) {
      return res.sendStatus(500);
    }
    res.download(`/tmp/${id}.pdf`);
  });
});
