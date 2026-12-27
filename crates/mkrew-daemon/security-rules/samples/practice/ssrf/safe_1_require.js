const express = require("express");
const app = express();
const axios = require("axios");
app.get("/user/:id", async (req, res) => {
  const url = `https://api.example.com/users/${req.params.id}`;
  const { data } = await axios.get(url, { params: { q: req.query.q } });
  res.json(data);
});
