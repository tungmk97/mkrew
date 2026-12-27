import express from "express";
import fs from "node:fs/promises";
import path from "node:path";

const app = express();
app.post("/x", async (req, res) => {
  const project = req.body.project as string;
  await fs.mkdir(path.join("/srv/projects", project), { recursive: true });
  res.sendStatus(201);
});
