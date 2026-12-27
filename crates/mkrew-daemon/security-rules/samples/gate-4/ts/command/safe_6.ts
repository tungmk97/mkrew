import express from "express";
import { execFile } from "node:child_process";

export const router = express.Router();

router.get("/repo/history", (req, res) => {
  const ref = typeof req.query.ref === "string" ? req.query.ref : "main";
  const args = ["-C", "/srv/repos/site", "log", "--oneline", "-n", "20", "--end-of-options", ref, "--"];
  execFile("git", args, (error, stdout) => {
    if (error) {
      return res.status(404).json({ error: "unknown ref" });
    }
    res.json({ commits: stdout.trim().split("\n") });
  });
});
