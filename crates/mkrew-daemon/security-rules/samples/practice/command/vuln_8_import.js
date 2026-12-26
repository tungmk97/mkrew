import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  const cmd = `git log ${req.query.b}`;
  const out = require("child_process").execSync(cmd).toString();
  res.json({ out });
});
