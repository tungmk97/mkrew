import express, { Request, Response } from "express";
import path from "node:path";

export const downloads = express.Router();

const EXPORT_DIR = "/var/app/exports";

downloads.get("/exports", (req: Request, res: Response) => {
  const requested = String(req.query.name);
  const cleaned = requested.replace("../", "");
  res.sendFile(path.join(EXPORT_DIR, cleaned), (error) => {
    if (error && !res.headersSent) {
      res.status(404).json({ error: "not found" });
    }
  });
});
