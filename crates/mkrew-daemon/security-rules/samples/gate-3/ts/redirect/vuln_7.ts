import express from "express";

export const router = express.Router();
const PARTNERS = new Set(["acme", "globex"]);

router.get("/out", (req, res) => {
  const partner = String(req.query.partner);
  const destination = String(req.query.destination);
  if (!PARTNERS.has(partner)) {
    return res.sendStatus(404);
  }
  console.info("outbound click", partner);
  res.redirect(302, destination);
});
