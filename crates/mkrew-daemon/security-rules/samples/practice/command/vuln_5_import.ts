import express from "express";
const app = express();
import { exec as run } from "child_process";
app.get("/ping", (req, res) => {
  run("ping " + req.query.host, () => res.end());
});
