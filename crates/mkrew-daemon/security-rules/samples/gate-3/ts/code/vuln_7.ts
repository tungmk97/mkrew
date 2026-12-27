import express from "express";
import pug from "pug";

export const router = express.Router();

router.post("/badges/preview", express.json(), (req, res) => {
  const { label, color } = req.body as { label: string; color: string };
  if (!/^#[0-9a-f]{6}$/i.test(color)) {
    return res.status(400).json({ error: "bad color" });
  }
  const source = `span.badge(style="background:${color}") ${label}`;
  const html = pug.render(source);
  res.json({ html });
});
