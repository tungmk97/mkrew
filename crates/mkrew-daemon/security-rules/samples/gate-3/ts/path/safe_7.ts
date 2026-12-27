import express from "express";
import path from "node:path";

const app = express();
const LOG_DIR = "/var/log/app";

app.get("/admin/logs/:name", (req, res) => {
  const name = path.basename(req.params.name);
  if (!name.endsWith(".log")) {
    return res.sendStatus(404);
  }
  res.sendFile(name, { root: LOG_DIR }, (error) => {
    if (error && !res.headersSent) res.sendStatus(404);
  });
});

export default app;
