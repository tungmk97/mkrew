import express from "express";
import { exec } from "child_process";

const app = express();
app.post("/x", async (req, res) => {
  const host = req.body.host as string;
  if (!/^[^\s]+$/.test(host)) return res.status(400).end();
  exec(`ping -c 1 ${host}`, (e, out) => res.json({ out }));
});
