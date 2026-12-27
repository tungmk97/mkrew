import express, { Request, Response } from "express";

export const outbound = express.Router();

const PARTNERS = new Set(["acme", "globex"]);

outbound.get("/out", (req: Request, res: Response) => {
  const partner = String(req.query.partner);
  const url = String(req.query.url);
  if (!PARTNERS.has(partner)) {
    return res.status(404).json({ error: "unknown partner" });
  }
  console.info("outbound click", { partner });
  res.redirect(302, url);
});
