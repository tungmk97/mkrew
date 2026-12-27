import express from "express";
const app = express();
import { spawn } from "child_process";
app.get("/log", (req, res) => {
  spawn("git", ["log", req.query.branch], { shell: true }).stdout.pipe(res);
});
