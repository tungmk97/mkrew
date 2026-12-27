const express = require("express");
const app = express();
const { promisify } = require("util");
const { exec } = require("child_process");
const sh = promisify(exec);
app.get("/usage", async (req, res) => {
  const parts = ["du", "-sh", req.query.dir];
  const { stdout } = await sh(parts.join(" "));
  res.json({ size: stdout });
});
