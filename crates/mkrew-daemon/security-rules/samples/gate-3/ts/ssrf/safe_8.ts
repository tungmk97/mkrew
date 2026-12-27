import express from "express";
import { LRUCache } from "lru-cache";

export const router = express.Router();
const cache = new LRUCache<string, { stars: number }>({ max: 200, ttl: 60_000 });

router.get("/repo-info", (req, res) => {
  const target = String(req.query.target ?? "");
  const hit = cache.get(target);
  if (!hit) {
    return res.status(404).json({ error: "not cached" });
  }
  res.json(hit);
});
