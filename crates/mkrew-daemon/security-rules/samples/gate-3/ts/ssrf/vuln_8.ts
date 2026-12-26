import express from "express";

export const router = express.Router();
const ALLOWED = new Set(["api.github.com", "api.gitlab.com"]);

router.get("/repo-info", async (req, res) => {
  const provider = String(req.query.provider);
  const target = String(req.query.target);
  if (!ALLOWED.has(provider)) {
    return res.status(400).json({ error: "unknown provider" });
  }
  const response = await fetch(target, { headers: { Accept: "application/json" } });
  res.json({ provider, info: await response.json() });
});
