import express from "express";
import { exec } from "child_process";
import { isIP } from "node:net";

const app = express();
app.post("/x", async (req, res) => {
  const host = String(req.body.host);
  if (!isIP(host)) return res.status(400).json({ error: "bad ip" });
  exec(`ping -c 1 ${host}`, (e, out) => res.json({ out }));
});
