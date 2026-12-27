const express = require("express");
const app = express();
const users = require("./users");
app.get("/u/:id", async (req: any, res: any) => {
  const user = await users.find(req.params.id);
  res.send(user);
});
