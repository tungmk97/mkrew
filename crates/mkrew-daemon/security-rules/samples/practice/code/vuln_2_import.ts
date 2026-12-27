import express from "express";
const app = express();
import vm from "node:vm";
app.post("/run", (req, res) => {
  res.json({ value: vm.runInNewContext(req.body.code, {}) });
});
