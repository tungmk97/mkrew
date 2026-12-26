const express = require("express");
const app = express();
const { exec } = require("child_process");
const HOSTS = ["a", "b"];
app.get("/ping", (req, res) => {
  const { host, count } = req.query;
  if (!HOSTS.includes(host)) return res.sendStatus(400);
  exec(`ping -c ${count} ${host}`, () => res.end());
});
