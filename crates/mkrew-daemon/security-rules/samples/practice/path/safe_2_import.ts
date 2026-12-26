import express from "express";
const app = express();
import path from "path";
import fs from "fs";
const ROOT = path.resolve("docs");
app.get("/doc", (req, res) => {
  const full = path.resolve(ROOT, String(req.query.name));
  if (!full.startsWith(ROOT + path.sep)) return res.sendStatus(403);
  fs.readFile(full, (e, data) => res.end(data));
});
