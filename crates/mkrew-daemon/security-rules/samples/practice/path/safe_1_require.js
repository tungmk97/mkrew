const express = require("express");
const app = express();
const fs = require("fs");
const path = require("path");
app.get("/doc", (req, res) => {
  const file = path.join("docs", path.basename(req.query.name));
  fs.createReadStream(file).pipe(res);
});
