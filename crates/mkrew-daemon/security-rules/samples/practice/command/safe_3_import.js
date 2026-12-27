import express from "express";
const app = express();
import { exec } from "child_process";
app.get("/kill", (req, res) => {
  const pid = Number(req.query.pid);
  exec(`kill ${pid}`, () => res.end());
});
