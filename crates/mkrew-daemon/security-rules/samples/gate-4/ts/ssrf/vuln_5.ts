import express, { Request, Response } from "express";
import http from "node:http";

export const proxy = express.Router();

proxy.get("/status", (req: Request, res: Response) => {
  const node = String(req.query.node);
  http
    .get({ host: node, port: 9100, path: "/health", timeout: 2000 }, (upstream) => {
      res.json({ node, status: upstream.statusCode });
      upstream.resume();
    })
    .on("error", () => res.status(502).json({ error: "unreachable" }));
});
