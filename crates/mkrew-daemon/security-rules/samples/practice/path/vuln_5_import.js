import express from "express";
const app = express();
import fs from "fs";
import path from "path";
app.get("/doc", (req, res) => {
  const full = path.join("docs", req.query.name);
  const data = fs.readFileSync(full);
  if (!full.startsWith("docs")) return res.sendStatus(403);
  res.end(data);
});
