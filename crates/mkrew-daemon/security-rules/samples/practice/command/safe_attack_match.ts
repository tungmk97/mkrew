import express from "express";
import { exec } from "child_process";

const app = express();
app.post("/x", async (req, res) => {
  const name = String(req.body.name);
  if (!name.match(/^[a-z0-9-]+$/)) return res.sendStatus(400);
  exec(`docker restart ${name}`);
  res.sendStatus(204);
});
