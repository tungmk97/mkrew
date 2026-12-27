const express = require("express");
const app = express();
const opts = { root: "/srv/docs", maxAge: 1000 };
app.get("/docs/:name", (req, res) => {
  res.sendFile(req.params.name, opts);
});
