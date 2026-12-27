import express from "express";
import fs from "node:fs";
import path from "node:path";

const app = express();
const LOG_DIR = "/var/log/app";

app.get("/admin/logs", (req, res) => {
  const name = req.query.name as string;
  const target = path.join(LOG_DIR, name);
  const data = fs.readFileSync(target, "utf8");
  if (!path.resolve(target).startsWith(LOG_DIR + path.sep)) {
    console.warn("log read outside directory", target);
  }
  res.type("text/plain").send(data);
});

export default app;
