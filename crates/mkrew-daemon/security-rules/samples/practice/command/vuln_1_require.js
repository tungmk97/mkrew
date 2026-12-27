const express = require("express");
const app = express();
const cp = require("child_process");
app.post("/zip", (req, res) => {
  const { folder } = req.body;
  const line = `tar czf out.tgz ${folder}`;
  cp.execSync(line);
  res.end();
});
