const express = require("express");
const app = express();
const axios = require("axios");
app.post("/hook", async (req: any, res: any) => {
  await axios({ method: "post", url: req.body.callback, data: { ok: true } });
  res.end();
});
