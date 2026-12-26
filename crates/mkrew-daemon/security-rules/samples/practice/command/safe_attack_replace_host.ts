import express from "express";
import { exec } from "child_process";

const app = express();
app.post("/x", async (req, res) => {
  const host = String(req.body.host).replace(/[^a-zA-Z0-9.]/g, "");
  exec(`ping -c 1 ${host}`, (e, out) => res.json({ out }));
});
