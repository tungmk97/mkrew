import express from "express";
const app = express();
import { exec } from "child_process";
const TASKS = ["build", "lint"];
app.get("/run", (req, res) => {
  const task = String(req.query.task);
  if (!TASKS.includes(task)) return res.sendStatus(400);
  exec("npm run " + task, () => res.end());
});
