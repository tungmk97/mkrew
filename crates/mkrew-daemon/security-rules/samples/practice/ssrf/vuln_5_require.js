const express = require("express");
const app = express();
const https = require("https");
const DEFAULTS = { method: "GET", path: "/health" };
app.post("/check", (req, res) => {
  const target = { host: req.body.host };
  https.get({ ...DEFAULTS, ...target }, (up) =>
    res.json({ code: up.statusCode }),
  );
});
