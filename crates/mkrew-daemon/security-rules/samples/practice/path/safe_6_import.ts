import express from "express";
const app = express();
import fs from "fs";
import path from "path";
const ROOT = path.resolve("docs");
function isInside(file: string): boolean {
  const rel = path.relative(ROOT, file);
  return !rel.startsWith("..") && !path.isAbsolute(rel);
}
app.get("/doc", (req, res) => {
  const full = path.resolve(ROOT, String(req.query.name));
  if (!isInside(full)) return res.sendStatus(403);
  res.json({ text: fs.readFileSync(full, "utf8") });
});
