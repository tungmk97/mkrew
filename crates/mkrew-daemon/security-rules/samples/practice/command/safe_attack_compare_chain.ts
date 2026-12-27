import express from "express";
import { exec } from "child_process";

const app = express();
app.post("/x", async (req, res) => {
  const action = req.body.action;
  if (action !== "start" && action !== "stop") return res.sendStatus(400);
  exec(`systemctl ${action} myapp`);
  res.sendStatus(204);
});
