const express = require("express");
const app = express();
const { execFile } = require("child_process");
app.get("/log", (req, res) => {
  execFile("git", ["log", "--", req.query.file], (e, out) => res.json({ out }));
});
