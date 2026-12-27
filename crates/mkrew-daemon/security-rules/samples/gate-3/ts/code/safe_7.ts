import express from "express";
import pug from "pug";

export const router = express.Router();
const badge = pug.compile('span.badge(class=tone) #{label}');

router.post("/badges/preview", express.json(), (req, res) => {
  const label = String(req.body.label ?? "").slice(0, 40);
  const tone = req.body.tone === "warning" ? "warning" : "info";
  res.json({ html: badge({ label, tone }) });
});
